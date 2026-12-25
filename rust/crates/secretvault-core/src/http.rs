//! Minimal local Streamable HTTP transport for the phone-hosted MCP server.
//!
//! Loopback (`127.0.0.1`) is the default. An explicit opt-in LAN mode can bind
//! the Wi-Fi interface, but rejects non-private peers, requires a Host header
//! matching the device's local address, and still requires a per-client bearer
//! token. There is no cloud gateway or public listener.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::error::{Result, SvError};
use crate::models::McpServerStatus;
use crate::vault::Vault;

const HTTP_WORKERS: usize = 4;
const HTTP_QUEUE: usize = 16;
const MAX_HTTP_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_PROBE_RESPONSE_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy)]
struct ServerConfig {
    allow_lan: bool,
}

pub struct HttpServerHandle {
    pub port: u16,
    pub mode: &'static str,
    pub bind_address: String,
    pub lan_enabled: bool,
    stop: Arc<AtomicBool>,
    sender: Option<std::sync::mpsc::SyncSender<TcpStream>>,
    accept_join: Option<std::thread::JoinHandle<()>>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl HttpServerHandle {
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Drop the sender so idle workers leave their receive loop.
        self.sender.take();
        if let Some(j) = self.accept_join.take() {
            let _ = j.join();
        }
        for j in self.workers.drain(..) {
            let _ = j.join();
        }
    }
}

impl Vault {
    pub fn start_http_server(self: &Arc<Self>, requested_port: u16) -> Result<McpServerStatus> {
        self.start_http_server_with_mode(requested_port, false)
    }

    pub fn start_http_server_with_mode(
        self: &Arc<Self>,
        requested_port: u16,
        allow_lan: bool,
    ) -> Result<McpServerStatus> {
        // Hold the server slot lock across bind/spawn/store so two concurrent
        // starts cannot both bind listeners and leak the overwritten handle.
        let mut server_guard = self
            .http_server
            .lock()
            .map_err(|_| SvError::storage("server lock poisoned"))?;
        if let Some(h) = server_guard.as_ref() {
            return Ok(self.http_status_with(Some(h)));
        }
        let bind_addr = if allow_lan {
            format!("0.0.0.0:{requested_port}")
        } else {
            format!("127.0.0.1:{requested_port}")
        };
        let listener = TcpListener::bind(&bind_addr).map_err(SvError::io)?;
        let port = listener.local_addr().map_err(SvError::io)?.port();
        listener.set_nonblocking(true).map_err(SvError::io)?;

        let stop = Arc::new(AtomicBool::new(false));
        let config = ServerConfig { allow_lan };
        let (sender, receiver) = sync_channel::<TcpStream>(HTTP_QUEUE);
        let receiver = Arc::new(Mutex::new(receiver));

        let mut workers = Vec::with_capacity(HTTP_WORKERS);
        for idx in 0..HTTP_WORKERS {
            let vault = Arc::clone(self);
            let rx = Arc::clone(&receiver);
            let stop_worker = Arc::clone(&stop);
            match std::thread::Builder::new()
                .name(format!("secretvault-mcp-worker-{idx}"))
                .spawn(move || loop {
                    if stop_worker.load(Ordering::SeqCst) {
                        break;
                    }
                    let next = {
                        let guard = rx.lock().unwrap_or_else(|e| e.into_inner());
                        guard.recv_timeout(Duration::from_millis(120))
                    };
                    match next {
                        Ok(stream) => {
                            let _ = handle_connection(&vault, stream, config);
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }) {
                Ok(join) => workers.push(join),
                Err(e) => {
                    stop.store(true, Ordering::SeqCst);
                    drop(sender);
                    for j in workers.drain(..) {
                        let _ = j.join();
                    }
                    return Err(SvError::io(e));
                }
            }
        }

        let stop_thread = Arc::clone(&stop);
        let accept_sender = sender.clone();
        let join = match std::thread::Builder::new()
            .name("secretvault-mcp-accept".into())
            .spawn(move || {
                while !stop_thread.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, peer)) => {
                            let allowed = if config.allow_lan {
                                is_private_or_loopback(peer.ip())
                            } else {
                                peer.ip().is_loopback()
                            };
                            if allowed {
                                // Bounded queue: under burst load, drop new sockets
                                // instead of allocating unbounded threads/memory.
                                let _ = accept_sender.try_send(stream);
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(15));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(35)),
                    }
                }
            }) {
            Ok(join) => join,
            Err(e) => {
                stop.store(true, Ordering::SeqCst);
                drop(sender);
                for j in workers.drain(..) {
                    let _ = j.join();
                }
                return Err(SvError::io(e));
            }
        };

        let handle = HttpServerHandle {
            port,
            mode: if allow_lan { "lan" } else { "loopback" },
            bind_address: if allow_lan {
                "0.0.0.0".into()
            } else {
                "127.0.0.1".into()
            },
            lan_enabled: allow_lan,
            stop,
            sender: Some(sender),
            accept_join: Some(join),
            workers,
        };
        *server_guard = Some(handle);
        drop(server_guard);
        if let Err(e) = self.audit_conn(
            &self.conn.lock().unwrap_or_else(|e| e.into_inner()),
            "user",
            "mcp.server.start",
            "mcp_server",
            "",
            &format!(
                "port={port};mode={}",
                if allow_lan { "lan" } else { "loopback" }
            ),
        ) {
            let _ = self.stop_http_server();
            return Err(e);
        }
        let guard = self
            .http_server
            .lock()
            .map_err(|_| SvError::storage("server lock poisoned"))?;
        Ok(self.http_status_with(guard.as_ref()))
    }

    pub fn stop_http_server(&self) -> Result<McpServerStatus> {
        let handle = {
            let mut guard = self
                .http_server
                .lock()
                .map_err(|_| SvError::storage("server lock poisoned"))?;
            guard.take()
        };
        if let Some(h) = handle {
            h.stop();
            let _ = self.audit_conn(
                &self.conn.lock().unwrap_or_else(|e| e.into_inner()),
                "user",
                "mcp.server.stop",
                "mcp_server",
                "",
                "",
            );
        }
        Ok(self.http_status_with(None))
    }

    fn http_status_with(&self, handle: Option<&HttpServerHandle>) -> McpServerStatus {
        let running = handle.is_some();
        let port = handle.map(|h| h.port).unwrap_or(0);
        let (lan_enabled, mode) = handle
            .map(|h| (h.lan_enabled, h.mode.to_string()))
            .unwrap_or_else(|| (false, "loopback".to_string()));
        let (active, revoked) = {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let now = crate::now_ms();
            let active: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM mcp_clients WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > ?1)",
                    [now],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let revoked: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM mcp_clients WHERE revoked_at IS NOT NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            (active, revoked)
        };
        let endpoint = if !running {
            String::new()
        } else if lan_enabled {
            format!("http://<phone-lan-ip>:{port}/mcp")
        } else {
            format!("http://127.0.0.1:{port}/mcp")
        };
        let note = if !running {
            "Server is stopped. Start it from MCP connections or the background service."
                .to_string()
        } else if lan_enabled {
            format!("Opt-in private LAN mode: bind 0.0.0.0:{port}, non-private peers are rejected, Host must match the phone's local address, and a bearer token is required. Never port-forward this service to the internet. Revoked clients: {revoked}.")
        } else {
            format!("Loopback only (127.0.0.1:{port}). Requires a client bearer token created in SecretVault. Revoked clients: {revoked}. No cloud gateway or public listener.")
        };
        McpServerStatus {
            running,
            port,
            endpoint,
            active_clients: active,
            mode,
            bind_address: if !running {
                String::new()
            } else if lan_enabled {
                "0.0.0.0".into()
            } else {
                "127.0.0.1".into()
            },
            lan_enabled,
            note,
        }
    }

    pub fn http_server_status(&self) -> Result<McpServerStatus> {
        let guard = self
            .http_server
            .lock()
            .map_err(|_| SvError::storage("server lock poisoned"))?;
        Ok(self.http_status_with(guard.as_ref()))
    }
}

/// Probes the loopback MCP listener for the in-app connection tester. Returns
/// structured status without exposing any token in errors or audit logs.
pub fn probe_local_mcp(port: u16, token: Option<&str>) -> Result<serde_json::Value> {
    if port < 1024 {
        return Err(SvError::invalid("port must be between 1024 and 65535"));
    }
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let timeout = Duration::from_millis(1500);
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(SvError::io)?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let health_req =
        format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(health_req.as_bytes())
        .map_err(SvError::io)?;
    let health_resp = read_http_response_capped(&mut stream);
    let health_text = String::from_utf8_lossy(&health_resp);
    let health_status = parse_http_status(&health_text);
    if health_status != Some(200) {
        return Ok(serde_json::json!({
            "reachable": true,
            "health_ok": false,
            "health_status": health_status.unwrap_or(0),
            "auth_status": 0,
            "auth_ok": false,
            "message": "Listener responded but /health was not OK"
        }));
    }
    let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(serde_json::json!({
            "reachable": true,
            "health_ok": true,
            "health_status": 200,
            "auth_status": 0,
            "auth_ok": false,
            "token_tested": false,
            "message": "Local listener is healthy. Add a client token to test authentication."
        }));
    };
    if token.len() > 256 || token.bytes().any(|b| b <= 0x20 || b >= 0x7f) {
        return Err(SvError::invalid("client token contains invalid characters"));
    }
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"secretvault-self-test","version":"1"}}}"#;
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut auth_stream = TcpStream::connect_timeout(&addr, timeout).map_err(SvError::io)?;
    let _ = auth_stream.set_read_timeout(Some(timeout));
    let _ = auth_stream.set_write_timeout(Some(timeout));
    auth_stream.write_all(req.as_bytes()).map_err(SvError::io)?;
    let auth_resp = read_http_response_capped(&mut auth_stream);
    let auth_text = String::from_utf8_lossy(&auth_resp);
    let auth_status = parse_http_status(&auth_text).unwrap_or(0);
    let auth_ok = auth_status == 200 && auth_text.contains("\"result\"");
    let message = match auth_status {
        200 if auth_ok => "Listener is healthy and the client token was accepted.",
        401 => "Token was rejected or revoked. Check the token and client scopes.",
        429 => "Rate limit reached. Wait a minute and try again.",
        200 => "Token was accepted but the MCP initialize response was unexpected.",
        _ => "Connection test failed.",
    };
    Ok(serde_json::json!({
        "reachable": true,
        "health_ok": true,
        "health_status": 200,
        "auth_status": auth_status,
        "auth_ok": auth_ok,
        "token_tested": true,
        "message": message
    }))
}

fn read_http_response_capped(stream: &mut TcpStream) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = stream.take(MAX_PROBE_RESPONSE_BYTES).read_to_end(&mut out);
    out
}

fn parse_http_status(response: &str) -> Option<u16> {
    let line = response.lines().next()?;
    let mut parts = line.split_whitespace();
    let version = parts.next()?;
    if !version.starts_with("HTTP/") {
        return None;
    }
    parts.next()?.parse().ok()
}

fn is_private_or_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4 == Ipv4Addr::LOCALHOST
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            let seg = v6.segments();
            // fc00::/7 unique local, fe80::/10 link-local.
            (seg[0] & 0xfe00) == 0xfc00 || (seg[0] & 0xffc0) == 0xfe80 || v6 == Ipv6Addr::LOCALHOST
        }
    }
}

fn handle_connection(vault: &Vault, mut stream: TcpStream, config: ServerConfig) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(4))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let local_ip = stream
        .local_addr()
        .ok()
        .map(|a| a.ip().to_string())
        .unwrap_or_default();
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.len() > 20_000 {
                    return respond(&mut stream, 431, "text/plain", b"headers too large");
                }
                if let Some(pos) = find_subsequence(&buf, b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                return Ok(())
            }
            Err(e) => return Err(SvError::io(e)),
        }
    }
    let header_text = String::from_utf8_lossy(&buf[..header_end - 4]).to_string();
    let mut lines = header_text.split("\r\n");
    let Some(request_line) = lines.next() else {
        return respond(&mut stream, 400, "text/plain", b"bad request");
    };
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() != 3 {
        return respond(&mut stream, 400, "text/plain", b"bad request");
    }
    let (method, path, version) = (parts[0], parts[1], parts[2]);
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return respond(
            &mut stream,
            505,
            "text/plain",
            b"HTTP version not supported",
        );
    }
    if !method.chars().all(|c| c.is_ascii_uppercase()) || !path.starts_with('/') {
        return respond(
            &mut stream,
            400,
            "application/json",
            br#"{"error":"bad request target"}"#,
        );
    }
    let mut headers = std::collections::HashMap::new();
    if lines.clone().count() > 64 {
        return respond(
            &mut stream,
            431,
            "application/json",
            br#"{"error":"too many headers"}"#,
        );
    }
    for line in lines {
        if line.starts_with(' ') || line.starts_with('\t') {
            return respond(
                &mut stream,
                400,
                "application/json",
                br#"{"error":"folded headers are not allowed"}"#,
            );
        }
        let Some((k, v)) = line.split_once(':') else {
            return respond(
                &mut stream,
                400,
                "application/json",
                br#"{"error":"malformed header"}"#,
            );
        };
        let key = k.trim().to_ascii_lowercase();
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return respond(
                &mut stream,
                400,
                "application/json",
                br#"{"error":"malformed header name"}"#,
            );
        }
        let value = v.trim();
        if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
            return respond(
                &mut stream,
                400,
                "application/json",
                br#"{"error":"malformed header value"}"#,
            );
        }
        if matches!(
            key.as_str(),
            "host"
                | "content-length"
                | "authorization"
                | "content-type"
                | "origin"
                | "accept"
                | "transfer-encoding"
        ) && headers.contains_key(&key)
        {
            return respond(
                &mut stream,
                400,
                "application/json",
                br#"{"error":"duplicate header"}"#,
            );
        }
        headers.insert(key, value.to_string());
    }
    // DNS-rebinding / CSRF hardening. The Host header is mandatory and must
    // name the loopback interface (or, in LAN mode, the exact local address).
    let listen_port = stream.local_addr().map(|a| a.port()).unwrap_or(0);
    let Some((host_only, host_port)) = headers.get("host").and_then(|h| parse_authority(h)) else {
        return respond(
            &mut stream,
            400,
            "application/json",
            br#"{"error":"valid Host header required"}"#,
        );
    };
    if host_port.is_some_and(|p| p != listen_port) {
        return respond(
            &mut stream,
            403,
            "application/json",
            br#"{"error":"invalid host port"}"#,
        );
    }
    let host_ok = is_loopback_host(&host_only)
        || (config.allow_lan && !local_ip.is_empty() && host_only == local_ip.to_ascii_lowercase());
    if !host_ok {
        return respond(
            &mut stream,
            403,
            "application/json",
            br#"{"error":"invalid host"}"#,
        );
    }
    if let Some(origin) = headers.get("origin") {
        // Origin must be a real http:// loopback/LAN authority on this exact
        // port. Prefix matching (e.g. `http://127.0.0.1.evil.com`) is rejected.
        let Some(rest) = origin.strip_prefix("http://") else {
            return respond(
                &mut stream,
                403,
                "application/json",
                br#"{"error":"origin not allowed"}"#,
            );
        };
        let Some((origin_host, origin_port)) = parse_authority(rest) else {
            return respond(
                &mut stream,
                403,
                "application/json",
                br#"{"error":"origin not allowed"}"#,
            );
        };
        let origin_ok = (is_loopback_host(&origin_host)
            || (config.allow_lan
                && !local_ip.is_empty()
                && origin_host == local_ip.to_ascii_lowercase()))
            && origin_port.unwrap_or(80) == listen_port;
        if !origin_ok {
            return respond(
                &mut stream,
                403,
                "application/json",
                br#"{"error":"origin not allowed"}"#,
            );
        }
    }
    let path_only = path.split('?').next().unwrap_or(path);
    if method == "GET" && path_only == "/health" {
        return respond(
            &mut stream,
            200,
            "application/json",
            br#"{"status":"ok","service":"secretvault-mcp","transport":"streamable-http"}"#,
        );
    }
    if path_only != "/mcp" {
        return respond(
            &mut stream,
            404,
            "application/json",
            br#"{"error":"not found"}"#,
        );
    }
    if method == "GET" {
        let mut hdrs = [("Allow", "POST")];
        return respond_with_headers(
            &mut stream,
            405,
            "application/json",
            br#"{"error":"SSE stream not offered; POST JSON-RPC to /mcp"}"#,
            &mut hdrs,
        );
    }
    if method != "POST" {
        let mut hdrs = [("Allow", "POST")];
        return respond_with_headers(
            &mut stream,
            405,
            "application/json",
            br#"{"error":"method not allowed"}"#,
            &mut hdrs,
        );
    }
    if let Some(te) = headers.get("transfer-encoding") {
        if !te.eq_ignore_ascii_case("identity") {
            return respond(
                &mut stream,
                411,
                "application/json",
                br#"{"error":"Content-Length required"}"#,
            );
        }
    }
    let content_length: usize = match headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
    {
        Some(n) => n,
        None => {
            return respond(
                &mut stream,
                411,
                "application/json",
                br#"{"error":"Content-Length required"}"#,
            )
        }
    };
    if content_length > MAX_HTTP_BODY_BYTES {
        return respond(
            &mut stream,
            413,
            "application/json",
            br#"{"error":"request body too large"}"#,
        );
    }
    let content_type_ok = headers
        .get("content-type")
        .map(|ct| {
            ct.split(';')
                .next()
                .map(|m| m.trim().eq_ignore_ascii_case("application/json"))
                .unwrap_or(false)
        })
        .unwrap_or(false);
    if !content_type_ok {
        return respond(
            &mut stream,
            415,
            "application/json",
            br#"{"error":"Content-Type must be application/json"}"#,
        );
    }
    if let Some(accept) = headers.get("accept") {
        let a = accept.to_ascii_lowercase();
        if !a.contains("application/json") && !a.contains("text/event-stream") && !a.contains("*/*")
        {
            return respond(
                &mut stream,
                406,
                "application/json",
                br#"{"error":"Accept must allow application/json"}"#,
            );
        }
    }
    let token = headers
        .get("authorization")
        .and_then(|h| extract_bearer(h))
        .unwrap_or("");
    let enforce_unauth_limit = |stream: &mut TcpStream| -> Option<Result<()>> {
        // Failed/missing auth counts against a shared bucket to blunt guessing.
        if vault.check_rate_limit("http_unauth", 60, 60_000).is_err() {
            let mut hdrs = [("Retry-After", "60")];
            return Some(respond_with_headers(
                stream,
                429,
                "application/json",
                br#"{"error":"too many failed authentication attempts"}"#,
                &mut hdrs,
            ));
        }
        None
    };
    if token.is_empty() {
        if let Some(resp) = enforce_unauth_limit(&mut stream) {
            return resp;
        }
        let mut hdrs = [("WWW-Authenticate", "Bearer realm=\"secretvault\"")];
        return respond_with_headers(
            &mut stream,
            401,
            "application/json",
            br#"{"error":"bearer token required"}"#,
            &mut hdrs,
        );
    }
    let auth = match vault.authenticate_token(token) {
        Ok(a) => a,
        Err(_) => {
            if let Some(resp) = enforce_unauth_limit(&mut stream) {
                return resp;
            }
            let mut hdrs = [(
                "WWW-Authenticate",
                "Bearer realm=\"secretvault\", error=\"invalid_token\"",
            )];
            return respond_with_headers(
                &mut stream,
                401,
                "application/json",
                br#"{"error":"invalid or revoked token"}"#,
                &mut hdrs,
            );
        }
    };
    let bucket = format!("http:{}", auth.client_id);
    if let Err(e) = vault.check_rate_limit(&bucket, 120, 60_000) {
        return respond(
            &mut stream,
            429,
            "application/json",
            format!(r#"{{"error":"{}"}}"#, e.message).as_bytes(),
        );
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                body.extend_from_slice(&tmp[..n]);
                if body.len() > content_length {
                    body.truncate(content_length);
                    break;
                }
            }
            Err(_) => break,
        }
    }
    if body.len() < content_length {
        return respond(
            &mut stream,
            400,
            "application/json",
            br#"{"error":"incomplete request body"}"#,
        );
    }
    body.truncate(content_length);
    let text = match String::from_utf8(body) {
        Ok(t) => t,
        Err(_) => {
            return respond(
                &mut stream,
                400,
                "application/json",
                br#"{"error":"body must be UTF-8 JSON"}"#,
            )
        }
    };
    let response = vault.handle_mcp_message(&auth, &text);
    match response {
        Some(json) => respond(&mut stream, 200, "application/json", json.as_bytes()),
        None => respond(&mut stream, 202, "application/json", b""),
    }
}

/// Parses a Host/Origin authority (`host`, `host:port`, `[::1]`, `[::1]:port`)
/// into a lowercase canonical host and optional port. Rejects userinfo, paths,
/// whitespace, malformed ports and unbracketed IPv6 literals.
fn parse_authority(raw: &str) -> Option<(String, Option<u16>)> {
    let value = raw.trim();
    if value.is_empty()
        || value
            .bytes()
            .any(|b| b <= 0x20 || matches!(b, b'/' | b'\\' | b'@' | b'?' | b'#' | b'%'))
    {
        return None;
    }
    let (host, port_raw) = if let Some(rest) = value.strip_prefix('[') {
        let end = rest.find(']')?;
        let inside = &rest[..end];
        if inside.is_empty()
            || !inside
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return None;
        }
        let after = &rest[end + 1..];
        if after.is_empty() {
            (inside.to_string(), None)
        } else {
            let p = after.strip_prefix(':')?;
            (inside.to_string(), Some(p))
        }
    } else {
        if value.contains('[') || value.contains(']') {
            return None;
        }
        let mut split = value.split(':');
        let host = split.next()?;
        let port = split.next();
        if split.next().is_some() {
            return None; // unbracketed IPv6 or extra colons
        }
        if host.is_empty() {
            return None;
        }
        (host.to_string(), port)
    };
    let host = host.to_ascii_lowercase();
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == ':')
    {
        return None;
    }
    let port = match port_raw {
        None => None,
        Some(p) => {
            if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let n: u32 = p.parse().ok()?;
            if n == 0 || n > 65535 {
                return None;
            }
            Some(n as u16)
        }
    };
    Some((host, port))
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

/// Extracts the token from an `Authorization: Bearer <token>` header with a
/// case-insensitive scheme and exactly one token component.
fn extract_bearer(header: &str) -> Option<&str> {
    let mut parts = header.split_whitespace();
    let scheme = parts.next()?;
    let token = parts.next()?;
    if !scheme.eq_ignore_ascii_case("bearer") || parts.next().is_some() {
        return None;
    }
    Some(token)
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn respond(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) -> Result<()> {
    respond_with_headers(stream, status, content_type, body, &mut [])
}

fn respond_with_headers(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    extra: &mut [(&str, &str)],
) -> Result<()> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        411 => "Length Required",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        505 => "HTTP Version Not Supported",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra.iter() {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).map_err(SvError::io)?;
    stream.write_all(body).map_err(SvError::io)?;
    let _ = stream.flush();
    Ok(())
}
