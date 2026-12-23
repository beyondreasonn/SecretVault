//! Minimal loopback Streamable HTTP transport for the local MCP server.
//!
//! Binds 127.0.0.1 only, requires per-client bearer tokens, validates Host and
//! Origin headers, enforces body and header limits, rate-limits per token, and
//! never exposes a public interface. Remote access uses the Cloudflare gateway.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::error::{Result, SvError};
use crate::models::McpServerStatus;
use crate::vault::Vault;

#[derive(Debug)]
pub struct HttpServerHandle {
    pub port: u16,
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl HttpServerHandle {
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Vault {
    pub fn start_http_server(self: &Arc<Self>, requested_port: u16) -> Result<McpServerStatus> {
        {
            let guard = self
                .http_server
                .lock()
                .map_err(|_| SvError::storage("server lock poisoned"))?;
            if let Some(h) = guard.as_ref() {
                return Ok(self.http_status_with(Some(h.port)));
            }
        }
        let listener = TcpListener::bind(("127.0.0.1", requested_port)).map_err(SvError::io)?;
        let port = listener.local_addr().map_err(SvError::io)?.port();
        listener.set_nonblocking(true).map_err(SvError::io)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let vault = Arc::clone(self);
        let join = std::thread::Builder::new()
            .name("secretvault-mcp-http".into())
            .spawn(move || {
                while !stop_thread.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            let _ = handle_connection(&vault, stream);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(12));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(30)),
                    }
                }
            })
            .map_err(SvError::io)?;
        let mut guard = self
            .http_server
            .lock()
            .map_err(|_| SvError::storage("server lock poisoned"))?;
        *guard = Some(HttpServerHandle {
            port,
            stop,
            join: Some(join),
        });
        self.audit_conn(
            &self.conn.lock().unwrap_or_else(|e| e.into_inner()),
            "user",
            "mcp.server.start",
            "mcp_server",
            "",
            &format!("port={port}"),
        )?;
        Ok(self.http_status_with(Some(port)))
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

    fn http_status_with(&self, port: Option<u16>) -> McpServerStatus {
        let running = port.is_some();
        let port = port.unwrap_or(0);
        let (active, revoked) = {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let now = crate::now_ms();
            let active: i64 = conn.query_row(
                "SELECT COUNT(*) FROM mcp_clients WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > ?1)",
                [now], |r| r.get(0),
            ).unwrap_or(0);
            let revoked: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM mcp_clients WHERE revoked_at IS NOT NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            (active, revoked)
        };
        McpServerStatus {
            running, port,
            endpoint: if running { format!("http://127.0.0.1:{port}/mcp") } else { String::new() },
            active_clients: active,
            note: format!("Loopback only (127.0.0.1). Requires a client bearer token created in SecretVault. Revoked clients: {revoked}. Remote access is provided by the opt-in Cloudflare gateway, not by exposing this port."),
        }
    }

    pub fn http_server_status(&self) -> Result<McpServerStatus> {
        let port = {
            let guard = self
                .http_server
                .lock()
                .map_err(|_| SvError::storage("server lock poisoned"))?;
            guard.as_ref().map(|h| h.port)
        };
        Ok(self.http_status_with(port))
    }
}

fn handle_connection(vault: &Vault, mut stream: TcpStream) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(10))).ok();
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
    let mut headers = std::collections::HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    // DNS-rebinding / CSRF hardening for the loopback listener.
    if let Some(host) = headers.get("host") {
        let h = host.split(':').next().unwrap_or("").to_ascii_lowercase();
        if h != "127.0.0.1" && h != "localhost" && h != "[::1]" {
            return respond(
                &mut stream,
                403,
                "application/json",
                br#"{"error":"invalid host"}"#,
            );
        }
    }
    if let Some(origin) = headers.get("origin") {
        let ok = origin.starts_with("http://127.0.0.1") || origin.starts_with("http://localhost");
        if !ok {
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
    if content_length > 1_048_576 {
        return respond(
            &mut stream,
            413,
            "application/json",
            br#"{"error":"request body exceeds 1 MiB limit"}"#,
        );
    }
    if let Some(ct) = headers.get("content-type") {
        if !ct.to_ascii_lowercase().starts_with("application/json") {
            return respond(
                &mut stream,
                415,
                "application/json",
                br#"{"error":"Content-Type must be application/json"}"#,
            );
        }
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
    let auth_header = headers.get("authorization").cloned().unwrap_or_default();
    let token = auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
        .map(str::trim)
        .unwrap_or("");
    if token.is_empty() {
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
            // Count unauthenticated failures against a loopback bucket to blunt token guessing.
            let _ = vault.check_rate_limit("http_unauth", 60, 60_000);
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
