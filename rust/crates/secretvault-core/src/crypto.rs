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
fn backup_kdf_params(value: &serde_json::Value) -> Result<Params> {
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
