//! Application-layer cryptography for the local vault.
//!
//! Design summary (see docs/SECURITY.md for the full threat model):
//! - A random 256-bit vault master key is generated on-device. On Android it is
//!   wrapped by a hardware-backed Android Keystore AES-GCM key before being
//!   stored; on the host CLI it is kept in a 0600 key file.
//! - Separate encryption and blind-index keys are derived with HKDF-SHA256.
//! - Sensitive text fields are encrypted with XChaCha20-Poly1305 using a fresh
//!   random 192-bit nonce per value (nonce || ciphertext, base64 encoded).
//! - Searchable tokens are stored only as HMAC-SHA256(key=index_key, token)
//!   blind indexes; plaintext tokens never touch the database.
//! - This is server/device-side application encryption, **not** end-to-end
//!   encryption for portable backup exports. Backups are always manual; the
//!   app performs no automatic cloud sync.

use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

use crate::error::{Result, SvError};

type HmacSha256 = Hmac<Sha256>;

pub const MASTER_KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
/// Streaming encrypted-file format (`SVC1`): chunked XChaCha20-Poly1305.
/// Chunks are independently authenticated with their index and final flag in
/// AAD, so truncation at a record boundary and reordering are both detected.
pub const STREAM_MAGIC: &[u8; 4] = b"SVC1";
pub const STREAM_CHUNK_SIZE: usize = 1024 * 1024;
const STREAM_HEADER_LEN: usize = 8;
const STREAM_AAD_DOMAIN: &[u8] = b"secretvault-file-v1";

pub fn random_bytes(len: usize) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; len];
    getrandom::getrandom(&mut buf)
        .map_err(|e| SvError::crypto(format!("random source failed: {e}")))?;
    Ok(buf)
}

pub fn generate_master_key() -> Result<[u8; MASTER_KEY_LEN]> {
    let bytes = random_bytes(MASTER_KEY_LEN)?;
    let mut key = [0u8; MASTER_KEY_LEN];
    key.copy_from_slice(&bytes);
    Ok(key)
}

pub fn random_token(prefix: &str, nbytes: usize) -> Result<String> {
    let bytes = random_bytes(nbytes)?;
    Ok(format!("{prefix}{}", hex::encode(bytes)))
}

/// Opaque, non-secret identifier.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub struct VaultCrypto {
    master: [u8; MASTER_KEY_LEN],
    enc_key: [u8; 32],
    index_key: [u8; 32],
    content_key: [u8; 32],
}

impl Drop for VaultCrypto {
    fn drop(&mut self) {
        self.master.zeroize();
        self.enc_key.zeroize();
        self.index_key.zeroize();
        self.content_key.zeroize();
    }
}

impl VaultCrypto {
    pub fn new(master: [u8; MASTER_KEY_LEN]) -> Result<Self> {
        let hk = Hkdf::<Sha256>::new(Some(b"secretvault-v1-salt"), &master);
        let mut enc_key = [0u8; 32];
        let mut index_key = [0u8; 32];
        let mut content_key = [0u8; 32];
        hk.expand(b"field-encryption", &mut enc_key)
            .map_err(|_| SvError::crypto("HKDF expansion failed"))?;
        hk.expand(b"blind-index", &mut index_key)
            .map_err(|_| SvError::crypto("HKDF expansion failed"))?;
        hk.expand(b"content-hash", &mut content_key)
            .map_err(|_| SvError::crypto("HKDF expansion failed"))?;
        Ok(Self {
            master,
            enc_key,
            index_key,
            content_key,
        })
    }

    pub fn from_hex(hex_key: &str) -> Result<Self> {
        let bytes =
            hex::decode(hex_key.trim()).map_err(|_| SvError::invalid("master key must be hex"))?;
        if bytes.len() != MASTER_KEY_LEN {
            return Err(SvError::invalid(
                "master key must be 32 bytes (64 hex characters)",
            ));
        }
        let mut key = [0u8; MASTER_KEY_LEN];
        key.copy_from_slice(&bytes);
        Self::new(key)
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&self.enc_key).into())
    }

    /// Encrypt a UTF-8 string field. Output is `v1:<base64(nonce||ciphertext)>`.
    pub fn encrypt_str(&self, plaintext: &str) -> Result<String> {
        let ct = self.encrypt_bytes(plaintext.as_bytes())?;
        Ok(format!("v1:{}", B64.encode(ct)))
    }

    pub fn decrypt_str(&self, stored: &str) -> Result<String> {
        let encoded = stored
            .strip_prefix("v1:")
            .ok_or_else(|| SvError::crypto("unsupported ciphertext version"))?;
        let raw = B64
            .decode(encoded)
            .map_err(|_| SvError::crypto("invalid ciphertext encoding"))?;
        let pt = self.decrypt_bytes(&raw)?;
        String::from_utf8(pt).map_err(|_| SvError::crypto("plaintext is not valid UTF-8"))
    }

    pub fn encrypt_bytes(&self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let nonce_bytes = random_bytes(NONCE_LEN)?;
        let nonce = XNonce::from_slice(&nonce_bytes);
        let ciphertext = self
            .cipher()
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext,
                    aad: b"secretvault-v1",
                },
            )
            .map_err(|_| SvError::crypto("encryption failed"))?;
        let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    pub fn decrypt_bytes(&self, raw: &[u8]) -> Result<Vec<u8>> {
        if raw.len() <= NONCE_LEN {
            return Err(SvError::crypto("ciphertext too short"));
        }
        let (nonce_bytes, ciphertext) = raw.split_at(NONCE_LEN);
        let nonce = XNonce::from_slice(nonce_bytes);
        self.cipher()
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad: b"secretvault-v1",
                },
            )
            .map_err(|_| SvError::crypto("decryption failed (wrong key or corrupted data)"))
    }

    /// Encrypts an arbitrary-length stream into the `SVC1` chunked format.
    /// Memory use is bounded to one chunk regardless of file size. The
    /// callback receives cumulative plaintext bytes and may return a
    /// cancellation/IO error.
    pub fn encrypt_stream<R: Read, W: Write, F: FnMut(u64) -> Result<()>>(
        &self,
        mut reader: R,
        mut writer: W,
        mut on_progress: F,
    ) -> Result<u64> {
        let mut header = [0u8; STREAM_HEADER_LEN];
        header[..4].copy_from_slice(STREAM_MAGIC);
        header[4..8].copy_from_slice(&(STREAM_CHUNK_SIZE as u32).to_le_bytes());
        writer.write_all(&header).map_err(SvError::io)?;
        let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
        let mut total: u64 = 0;
        let mut index: u32 = 0;
        loop {
            let mut filled = 0usize;
            while filled < STREAM_CHUNK_SIZE {
                match reader.read(&mut buf[filled..]) {
                    Ok(0) => break,
                    Ok(n) => filled += n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(SvError::io(e)),
                }
            }
            let final_chunk = filled < STREAM_CHUNK_SIZE;
            let plaintext = &buf[..filled];
            let nonce_bytes = random_bytes(NONCE_LEN)?;
            let mut aad = Vec::with_capacity(STREAM_AAD_DOMAIN.len() + 13);
            aad.extend_from_slice(STREAM_AAD_DOMAIN);
            aad.extend_from_slice(&(STREAM_CHUNK_SIZE as u32).to_le_bytes());
            aad.extend_from_slice(&index.to_le_bytes());
            aad.push(final_chunk as u8);
            aad.extend_from_slice(&(filled as u32).to_le_bytes());
            let ciphertext = self
                .cipher()
                .encrypt(
                    XNonce::from_slice(&nonce_bytes),
                    Payload {
                        msg: plaintext,
                        aad: &aad,
                    },
                )
                .map_err(|_| SvError::crypto("encryption failed"))?;
            writer
                .write_all(&index.to_le_bytes())
                .and_then(|_| writer.write_all(&(filled as u32).to_le_bytes()))
                .and_then(|_| writer.write_all(&[final_chunk as u8]))
                .and_then(|_| writer.write_all(&nonce_bytes))
                .and_then(|_| writer.write_all(&ciphertext))
                .map_err(SvError::io)?;
            total += filled as u64;
            on_progress(total)?;
            if final_chunk {
                break;
            }
            index = index
                .checked_add(1)
                .ok_or_else(|| SvError::storage("file is too large for streaming format"))?;
        }
        writer.flush().map_err(SvError::io)?;
        Ok(total)
    }

    /// Decrypts an `SVC1` stream with bounded memory. Verifies chunk order,
    /// per-chunk authentication tags, exact chunk sizes and the final marker.
    pub fn decrypt_stream<R: Read, W: Write, F: FnMut(u64) -> Result<()>>(
        &self,
        mut reader: R,
        mut writer: W,
        mut on_progress: F,
    ) -> Result<u64> {
        let mut header = [0u8; STREAM_HEADER_LEN];
        reader
            .read_exact(&mut header)
            .map_err(|_| SvError::crypto("encrypted file is truncated or not a streaming file"))?;
        if &header[..4] != STREAM_MAGIC {
            return Err(SvError::crypto("unsupported encrypted file format"));
        }
        let chunk_size = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        if !(4096..=16 * 1024 * 1024).contains(&chunk_size) {
            return Err(SvError::crypto("invalid streaming chunk size"));
        }
        let mut expected_index: u32 = 0;
        let mut total: u64 = 0;
        loop {
            let mut rec = [0u8; 4 + 4 + 1 + NONCE_LEN];
            match reader.read_exact(&mut rec) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Err(SvError::crypto(
                        "encrypted file is truncated (missing final chunk)",
                    ))
                }
                Err(e) => return Err(SvError::io(e)),
            }
            let index = u32::from_le_bytes(rec[0..4].try_into().unwrap());
            let plain_len = u32::from_le_bytes(rec[4..8].try_into().unwrap()) as usize;
            let flags = rec[8];
            if index != expected_index {
                return Err(SvError::crypto("encrypted file chunk order is invalid"));
            }
            if flags > 1 {
                return Err(SvError::crypto("encrypted file flags are invalid"));
            }
            let final_chunk = flags == 1;
            if plain_len > chunk_size || (!final_chunk && plain_len != chunk_size) {
                return Err(SvError::crypto("encrypted file chunk length is invalid"));
            }
            let nonce = XNonce::from_slice(&rec[9..9 + NONCE_LEN]);
            let mut ciphertext = vec![0u8; plain_len + 16];
            reader
                .read_exact(&mut ciphertext)
                .map_err(|_| SvError::crypto("encrypted file is truncated inside a chunk"))?;
            let mut aad = Vec::with_capacity(STREAM_AAD_DOMAIN.len() + 13);
            aad.extend_from_slice(STREAM_AAD_DOMAIN);
            aad.extend_from_slice(&(chunk_size as u32).to_le_bytes());
            aad.extend_from_slice(&index.to_le_bytes());
            aad.push(if final_chunk { 1 } else { 0 });
            aad.extend_from_slice(&(plain_len as u32).to_le_bytes());
            let plaintext = self
                .cipher()
                .decrypt(
                    nonce,
                    Payload {
                        msg: &ciphertext,
                        aad: &aad,
                    },
                )
                .map_err(|_| SvError::crypto("decryption failed (wrong key or corrupted data)"))?;
            writer.write_all(&plaintext).map_err(SvError::io)?;
            total += plaintext.len() as u64;
            on_progress(total)?;
            if final_chunk {
                let mut trailing = [0u8; 1];
                if reader.read(&mut trailing).map_err(SvError::io)? != 0 {
                    return Err(SvError::crypto("encrypted file has trailing data"));
                }
                break;
            }
            expected_index = expected_index
                .checked_add(1)
                .ok_or_else(|| SvError::crypto("encrypted file has too many chunks"))?;
        }
        writer.flush().map_err(SvError::io)?;
        Ok(total)
    }

    /// Decrypts a file written either in legacy whole-buffer format or the
    /// chunked `SVC1` streaming format. New writes always use `SVC1`.
    pub fn decrypt_file_to_writer<W: Write, F: FnMut(u64) -> Result<()>>(
        &self,
        path: &Path,
        writer: &mut W,
        mut on_progress: F,
    ) -> Result<u64> {
        let mut f = File::open(path).map_err(SvError::io)?;
        let mut prefix = [0u8; 4];
        let n = f.read(&mut prefix).map_err(SvError::io)?;
        if n == 4 && &prefix == STREAM_MAGIC {
            f.seek(SeekFrom::Start(0)).map_err(SvError::io)?;
            return self.decrypt_stream(f, writer, on_progress);
        }
        // Legacy whole-file format was written before streaming support; these
        // files were bounded by the old 25 MB cap, so a one-time full read is
        // acceptable and preserves existing vaults without migration.
        let mut raw = prefix[..n].to_vec();
        f.read_to_end(&mut raw).map_err(SvError::io)?;
        let plaintext = self.decrypt_bytes(&raw)?;
        writer.write_all(&plaintext).map_err(SvError::io)?;
        writer.flush().map_err(SvError::io)?;
        on_progress(plaintext.len() as u64)?;
        Ok(plaintext.len() as u64)
    }

    /// Decrypts an attached blob held in memory, supporting both formats.
    pub fn decrypt_auto_bytes(&self, raw: &[u8]) -> Result<Vec<u8>> {
        if raw.starts_with(STREAM_MAGIC) {
            let mut out = Vec::new();
            self.decrypt_stream(Cursor::new(raw), &mut out, |_| Ok(()))?;
            Ok(out)
        } else {
            self.decrypt_bytes(raw)
        }
    }

    /// Deterministic blind index for a normalized token.
    pub fn blind_token(&self, token: &str) -> String {
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.index_key)
            .expect("HMAC accepts any key length");
        mac.update(b"tok:v1:");
        mac.update(token.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    /// Non-reversible content fingerprint for duplicate detection.
    pub fn content_hash(&self, title: &str, content: &str) -> String {
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.content_key)
            .expect("HMAC accepts any key length");
        mac.update(b"content:v1:");
        mac.update(normalize_content(title).as_bytes());
        mac.update(b"\x1f");
        mac.update(normalize_content(content).as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    pub fn tag_hash(&self, tag: &str) -> String {
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.index_key)
            .expect("HMAC accepts any key length");
        mac.update(b"tag:v1:");
        mac.update(normalize_content(tag).as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    pub fn entity_hash(&self, name: &str) -> String {
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.index_key)
            .expect("HMAC accepts any key length");
        mac.update(b"entity:v1:");
        mac.update(normalize_content(name).as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }
}

/// Normalize text for hashing/token comparison (lowercase, collapsed whitespace).
pub fn normalize_content(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.chars().flat_map(|c| c.to_lowercase()) {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim().to_string()
}

/// Text shared by the standalone chunked cipher (used for streaming
/// passphrase-encrypted backups) and `VaultCrypto`.
fn stream_aad(chunk_size: usize, index: u32, final_chunk: bool, plain_len: usize) -> Vec<u8> {
    let mut aad = Vec::with_capacity(STREAM_AAD_DOMAIN.len() + 13);
    aad.extend_from_slice(STREAM_AAD_DOMAIN);
    aad.extend_from_slice(&(chunk_size as u32).to_le_bytes());
    aad.extend_from_slice(&index.to_le_bytes());
    aad.push(if final_chunk { 1 } else { 0 });
    aad.extend_from_slice(&(plain_len as u32).to_le_bytes());
    aad
}

/// Standalone 256-bit key chunked XChaCha20-Poly1305 cipher with the same
/// on-disk `SVC1` framing as encrypted attachments. Used for passphrase
/// encrypted streaming backups.
pub struct ChunkCipher {
    key: [u8; 32],
}

impl Drop for ChunkCipher {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl ChunkCipher {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key }
    }

    pub fn aead(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&self.key).into())
    }

    pub fn encrypt_writer<W: Write>(&self, writer: W) -> Result<ChunkEncryptWriter<W>> {
        let mut inner = writer;
        let mut header = [0u8; STREAM_HEADER_LEN];
        header[..4].copy_from_slice(STREAM_MAGIC);
        header[4..8].copy_from_slice(&(STREAM_CHUNK_SIZE as u32).to_le_bytes());
        inner.write_all(&header).map_err(SvError::io)?;
        Ok(ChunkEncryptWriter {
            inner,
            cipher: self.aead(),
            buf: Vec::with_capacity(STREAM_CHUNK_SIZE.min(64 * 1024)),
            index: 0,
            total: 0,
            finished: false,
        })
    }

    pub fn decrypt_reader<R: Read>(&self, reader: R) -> Result<ChunkDecryptReader<R>> {
        ChunkDecryptReader::new(reader, self.aead())
    }
}

pub struct ChunkEncryptWriter<W: Write> {
    inner: W,
    cipher: XChaCha20Poly1305,
    buf: Vec<u8>,
    index: u32,
    total: u64,
    finished: bool,
}

impl<W: Write> ChunkEncryptWriter<W> {
    fn seal_record(&mut self, final_chunk: bool) -> Result<()> {
        let plaintext = std::mem::take(&mut self.buf);
        let nonce_bytes = random_bytes(NONCE_LEN)?;
        let nonce = XNonce::from_slice(&nonce_bytes);
        let aad = stream_aad(STREAM_CHUNK_SIZE, self.index, final_chunk, plaintext.len());
        let ciphertext = self
            .cipher
            .encrypt(
                nonce,
                Payload {
                    msg: &plaintext,
                    aad: &aad,
                },
            )
            .map_err(|_| SvError::crypto("encryption failed"))?;
        self.inner
            .write_all(&self.index.to_le_bytes())
            .and_then(|_| {
                self.inner
                    .write_all(&(plaintext.len() as u32).to_le_bytes())
            })
            .and_then(|_| self.inner.write_all(&[final_chunk as u8]))
            .and_then(|_| self.inner.write_all(&nonce_bytes))
            .and_then(|_| self.inner.write_all(&ciphertext))
            .map_err(SvError::io)?;
        self.total += plaintext.len() as u64;
        self.buf = Vec::with_capacity(STREAM_CHUNK_SIZE.min(64 * 1024));
        if !final_chunk {
            self.index = self
                .index
                .checked_add(1)
                .ok_or_else(|| SvError::storage("stream is too large for streaming format"))?;
        }
        Ok(())
    }

    /// Writes the final (possibly empty) authenticated chunk and returns the
    /// underlying writer plus total plaintext bytes.
    pub fn finish(mut self) -> Result<(W, u64)> {
        if !self.finished {
            self.seal_record(true)?;
            self.inner.flush().map_err(SvError::io)?;
            self.finished = true;
        }
        Ok((self.inner, self.total))
    }
}

impl<W: Write> Write for ChunkEncryptWriter<W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let original = data.len();
        let mut remaining = data;
        while !remaining.is_empty() {
            if self.buf.len() >= STREAM_CHUNK_SIZE {
                self.seal_record(false)
                    .map_err(|e| std::io::Error::other(e.message))?;
            }
            let room = STREAM_CHUNK_SIZE - self.buf.len();
            let take = room.min(remaining.len());
            self.buf.extend_from_slice(&remaining[..take]);
            remaining = &remaining[take..];
        }
        Ok(original)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

pub struct ChunkDecryptReader<R: Read> {
    inner: R,
    cipher: XChaCha20Poly1305,
    chunk_size: usize,
    next_index: u32,
    plain: Vec<u8>,
    pos: usize,
    done: bool,
}

fn stream_io_error(message: impl Into<String>) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.into())
}

impl<R: Read> ChunkDecryptReader<R> {
    fn new(mut inner: R, cipher: XChaCha20Poly1305) -> Result<Self> {
        let mut header = [0u8; STREAM_HEADER_LEN];
        inner
            .read_exact(&mut header)
            .map_err(|_| SvError::crypto("encrypted stream is truncated or missing header"))?;
        if &header[..4] != STREAM_MAGIC {
            return Err(SvError::crypto("unsupported encrypted stream format"));
        }
        let chunk_size = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        if !(4096..=16 * 1024 * 1024).contains(&chunk_size) {
            return Err(SvError::crypto("invalid encrypted stream chunk size"));
        }
        Ok(Self {
            inner,
            cipher,
            chunk_size,
            next_index: 0,
            plain: Vec::new(),
            pos: 0,
            done: false,
        })
    }

    fn load_next(&mut self) -> std::io::Result<()> {
        let mut rec = [0u8; 4 + 4 + 1 + NONCE_LEN];
        match self.inner.read_exact(&mut rec) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(stream_io_error(
                    "encrypted stream is truncated (missing final chunk)",
                ))
            }
            Err(e) => return Err(e),
        }
        let index = u32::from_le_bytes(rec[0..4].try_into().unwrap());
        let plain_len = u32::from_le_bytes(rec[4..8].try_into().unwrap()) as usize;
        let flags = rec[8];
        if index != self.next_index {
            return Err(stream_io_error("encrypted stream chunk order is invalid"));
        }
        if flags > 1 {
            return Err(stream_io_error("encrypted stream flags are invalid"));
        }
        let final_chunk = flags == 1;
        if plain_len > self.chunk_size || (!final_chunk && plain_len != self.chunk_size) {
            return Err(stream_io_error("encrypted stream chunk length is invalid"));
        }
        let nonce = XNonce::from_slice(&rec[9..9 + NONCE_LEN]);
        let mut ciphertext = vec![0u8; plain_len + 16];
        self.inner
            .read_exact(&mut ciphertext)
            .map_err(|_| stream_io_error("encrypted stream is truncated inside a chunk"))?;
        let aad = stream_aad(self.chunk_size, index, final_chunk, plain_len);
        let plaintext = self
            .cipher
            .decrypt(
                nonce,
                Payload {
                    msg: &ciphertext,
                    aad: &aad,
                },
            )
            .map_err(|_| stream_io_error("decryption failed (wrong key or corrupted data)"))?;
        if final_chunk {
            let mut trailing = [0u8; 1];
            if self.inner.read(&mut trailing)? != 0 {
                return Err(stream_io_error("encrypted stream has trailing data"));
            }
            self.done = true;
        } else {
            self.next_index = self
                .next_index
                .checked_add(1)
                .ok_or_else(|| stream_io_error("encrypted stream has too many chunks"))?;
        }
        self.plain = plaintext;
        self.pos = 0;
        Ok(())
    }

    /// Reads the next chunk eagerly; useful before handing the reader to an
    /// importer that prefers explicit errors.
    pub fn prime(&mut self) -> Result<()> {
        if self.plain.is_empty() && !self.done {
            self.load_next().map_err(map_stream_io)?;
        }
        Ok(())
    }
}

pub fn map_stream_io(e: std::io::Error) -> SvError {
    if e.kind() == std::io::ErrorKind::InvalidData {
        let msg = e.to_string();
        SvError::crypto(
            msg.strip_prefix("InvalidData: ")
                .unwrap_or(&msg)
                .to_string(),
        )
    } else {
        SvError::io(e)
    }
}

impl<R: Read> Read for ChunkDecryptReader<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.pos < self.plain.len() {
                let n = (self.plain.len() - self.pos).min(out.len());
                out[..n].copy_from_slice(&self.plain[self.pos..self.pos + n]);
                self.pos += n;
                return Ok(n);
            }
            if self.done {
                return Ok(0);
            }
            self.load_next()?;
        }
    }
}

/// Encrypted backup envelope using Argon2id + XChaCha20-Poly1305.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct EncryptedBackupEnvelope {
    pub format: String,
    pub kdf: String,
    pub kdf_params: serde_json::Value,
    pub salt: String,
    pub nonce_ciphertext: String,
}

pub fn encrypt_backup_with_passphrase(plaintext: &[u8], passphrase: &str) -> Result<String> {
    if passphrase.len() < 8 {
        return Err(SvError::invalid(
            "backup passphrase must be at least 8 characters",
        ));
    }
    let salt = random_bytes(16)?;
    let params =
        Params::new(19 * 1024, 2, 1, None).map_err(|_| SvError::crypto("invalid Argon2 params"))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon
        .hash_password_into(passphrase.as_bytes(), &salt, &mut key)
        .map_err(|_| SvError::crypto("key derivation failed"))?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    key.zeroize();
    let nonce_bytes = random_bytes(NONCE_LEN)?;
    let nonce = XNonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad: b"secretvault-backup-v1",
            },
        )
        .map_err(|_| SvError::crypto("backup encryption failed"))?;
    let mut combined = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    let envelope = EncryptedBackupEnvelope {
        format: "secretvault-backup-v1".into(),
        kdf: "argon2id".into(),
        kdf_params: serde_json::json!({"m_cost_kib": 19 * 1024, "t_cost": 2, "p_cost": 1}),
        salt: hex::encode(salt),
        nonce_ciphertext: B64.encode(combined),
    };
    Ok(serde_json::to_string_pretty(&envelope)?)
}

/// Validates backup KDF parameters from the envelope. Values are bounded so a
/// malicious backup cannot request gigabytes of Argon2 memory or huge CPU time.
pub(crate) fn backup_kdf_params(value: &serde_json::Value) -> Result<Params> {
    const DEFAULT_M: u64 = 19 * 1024;
    const DEFAULT_T: u64 = 2;
    const DEFAULT_P: u64 = 1;
    let m = value
        .get("m_cost_kib")
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_M);
    let t = value
        .get("t_cost")
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_T);
    let p = value
        .get("p_cost")
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_P);
    if !(8 * 1024..=262_144).contains(&m) || !(1..=10).contains(&t) || !(1..=4).contains(&p) {
        return Err(SvError::invalid(
            "unsupported backup KDF parameters (bounds: 8–256 MiB memory, 1–10 passes, 1–4 lanes)",
        ));
    }
    let m32 = u32::try_from(m).map_err(|_| SvError::invalid("invalid Argon2 memory cost"))?;
    let t32 = u32::try_from(t).map_err(|_| SvError::invalid("invalid Argon2 time cost"))?;
    let p32 = u32::try_from(p).map_err(|_| SvError::invalid("invalid Argon2 lane count"))?;
    Params::new(m32, t32, p32, None).map_err(|_| SvError::invalid("invalid Argon2 params"))
}

pub fn decrypt_backup_with_passphrase(envelope_json: &str, passphrase: &str) -> Result<Vec<u8>> {
    let env: EncryptedBackupEnvelope = serde_json::from_str(envelope_json)?;
    if env.format != "secretvault-backup-v1" || env.kdf != "argon2id" {
        return Err(SvError::invalid("unsupported backup format"));
    }
    let salt = hex::decode(&env.salt).map_err(|_| SvError::invalid("invalid backup salt"))?;
    if salt.len() < 16 || salt.len() > 64 {
        return Err(SvError::invalid("invalid backup salt"));
    }
    let combined = B64
        .decode(&env.nonce_ciphertext)
        .map_err(|_| SvError::invalid("invalid backup payload"))?;
    if combined.len() <= NONCE_LEN {
        return Err(SvError::invalid("backup payload too short"));
    }
    let params = backup_kdf_params(&env.kdf_params)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon
        .hash_password_into(passphrase.as_bytes(), &salt, &mut key)
        .map_err(|_| SvError::invalid("backup passphrase is incorrect"))?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    key.zeroize();
    let (nonce_bytes, ciphertext) = combined.split_at(NONCE_LEN);
    let nonce = XNonce::from_slice(nonce_bytes);
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: ciphertext,
                aad: b"secretvault-backup-v1",
            },
        )
        .map_err(|_| SvError::invalid("backup passphrase is incorrect or data is corrupted"))
}

/// Derives the 32-byte key for a passphrase-encrypted streaming backup.
/// Validates the bounded KDF parameters first so hostile files cannot force
/// excessive memory or CPU use.
pub fn derive_backup_key(
    passphrase: &str,
    salt: &[u8],
    kdf_params: &serde_json::Value,
) -> Result<[u8; 32]> {
    if passphrase.is_empty() {
        return Err(SvError::invalid("backup passphrase is required"));
    }
    if salt.len() < 16 || salt.len() > 64 {
        return Err(SvError::invalid("invalid backup salt"));
    }
    let params = backup_kdf_params(kdf_params)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|_| SvError::crypto("key derivation failed"))?;
    Ok(key)
}

pub fn new_backup_kdf_header(passphrase: &str) -> Result<(Vec<u8>, serde_json::Value, [u8; 32])> {
    if passphrase.len() < 8 {
        return Err(SvError::invalid(
            "backup passphrase must be at least 8 characters",
        ));
    }
    let salt = random_bytes(16)?;
    let kdf_params = serde_json::json!({"m_cost_kib": 19 * 1024, "t_cost": 2, "p_cost": 1});
    let key = derive_backup_key(passphrase, &salt, &kdf_params)?;
    Ok((salt, kdf_params, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crypto() -> VaultCrypto {
        VaultCrypto::new([7u8; 32]).unwrap()
    }

    #[test]
    fn roundtrip_string_and_unique_nonces() {
        let c = crypto();
        let a = c.encrypt_str("hello secret").unwrap();
        let b = c.encrypt_str("hello secret").unwrap();
        assert_ne!(a, b, "nonce reuse would be catastrophic");
        assert!(!a.contains("hello"));
        assert_eq!(c.decrypt_str(&a).unwrap(), "hello secret");
        assert_eq!(c.decrypt_str(&b).unwrap(), "hello secret");
    }

    #[test]
    fn tamper_detection_and_wrong_key() {
        let c = crypto();
        let mut raw = c.encrypt_bytes(b"important").unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0x01;
        assert!(c.decrypt_bytes(&raw).is_err());
        let stored = c.encrypt_str("x").unwrap();
        let other = VaultCrypto::new([8u8; 32]).unwrap();
        assert!(other.decrypt_str(&stored).is_err());
    }

    #[test]
    fn blind_tokens_are_keyed_and_stable() {
        let c = crypto();
        let other = VaultCrypto::new([9u8; 32]).unwrap();
        assert_eq!(c.blind_token("wizard"), c.blind_token("wizard"));
        assert_ne!(c.blind_token("wizard"), other.blind_token("wizard"));
        assert_ne!(c.blind_token("wizard"), c.blind_token("wizards"));
    }

    #[test]
    fn backup_envelope_roundtrip_and_wrong_passphrase() {
        let env = encrypt_backup_with_passphrase(b"{\"data\":1}", "correct horse").unwrap();
        assert!(!env.contains("data"));
        assert_eq!(
            decrypt_backup_with_passphrase(&env, "correct horse").unwrap(),
            b"{\"data\":1}"
        );
        assert!(decrypt_backup_with_passphrase(&env, "wrong passphrase").is_err());
        assert!(encrypt_backup_with_passphrase(b"x", "short").is_err());
    }
}
