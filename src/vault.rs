//! Application-level encryption for secrets stored in the SQLite database.
//! AES-256-GCM, random 96-bit nonce per seal, secret NAME bound as AAD (a blob can't be swapped between names).
//! The 256-bit master key lives in its own owner-only file (`$SECRETS_DIR/master_key`), NOT in the database,
//! so a DB dump / backup / export alone reveals nothing.
use aes_gcm::{aead::{Aead, KeyInit, Payload}, Aes256Gcm, Nonce};
use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::path::Path;

const KEY_FILE: &str = "master_key";
const PREFIX: &str = "v1.";

pub struct Vault {
    cipher: Aes256Gcm,
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn from_hex(s: &str) -> Result<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        bail!("bad master key encoding");
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| anyhow!(e))).collect()
}

impl Vault {
    /// Load the master key, generating (and storing 0600) a fresh one on first start.
    pub fn load_or_create(dir: &Path) -> Result<Self> {
        let path = dir.join(KEY_FILE);
        let hex = match std::fs::read_to_string(&path) {
            Ok(s) => s.trim().to_string(),
            Err(_) => {
                let mut k = [0u8; 32];
                getrandom::getrandom(&mut k).map_err(|e| anyhow!("rng: {e}"))?;
                let h = to_hex(&k);
                crate::secrets::write(dir, KEY_FILE, &h).context("cannot create master key file")?;
                tracing::info!("generated a new vault master key at {}", path.display());
                h
            }
        };
        Self::from_hex(&hex)
    }

    pub fn from_hex(hex: &str) -> Result<Self> {
        let bytes = from_hex(hex)?;
        if bytes.len() != 32 {
            bail!("master key must be 32 bytes");
        }
        Ok(Self { cipher: Aes256Gcm::new_from_slice(&bytes).map_err(|_| anyhow!("bad key"))? })
    }

    pub fn seal(&self, name: &str, plain: &str) -> Result<String> {
        let mut nonce = [0u8; 12];
        getrandom::getrandom(&mut nonce).map_err(|e| anyhow!("rng: {e}"))?;
        let ct = self
            .cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain.as_bytes(), aad: name.as_bytes() })
            .map_err(|_| anyhow!("encryption failed"))?;
        let mut out = nonce.to_vec();
        out.extend(ct);
        Ok(format!("{PREFIX}{}", B64.encode(out)))
    }

    pub fn open(&self, name: &str, blob: &str) -> Result<String> {
        let raw = B64.decode(blob.strip_prefix(PREFIX).context("unknown blob version")?)?;
        if raw.len() < 12 + 16 {
            bail!("blob too short");
        }
        let (nonce, ct) = raw.split_at(12);
        let pt = self
            .cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad: name.as_bytes() })
            .map_err(|_| anyhow!("decryption failed (wrong master key, wrong name or tampered data)"))?;
        Ok(String::from_utf8(pt)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(b: u8) -> Vault {
        Vault::from_hex(&to_hex(&[b; 32])).unwrap()
    }
    #[test]
    fn round_trip_and_random_nonce() {
        let vault = v(7);
        let a = vault.seal("garmin_personal_api_key", "s3cret").unwrap();
        let b = vault.seal("garmin_personal_api_key", "s3cret").unwrap();
        assert_ne!(a, b);
        assert!(!a.contains("s3cret"));
        assert_eq!(vault.open("garmin_personal_api_key", &a).unwrap(), "s3cret");
    }
    #[test]
    fn wrong_key_wrong_name_and_tamper_fail() {
        let blob = v(1).seal("a", "x").unwrap();
        assert!(v(2).open("a", &blob).is_err());
        assert!(v(1).open("b", &blob).is_err());
        let mut t = blob.clone();
        t.push('A');
        assert!(v(1).open("a", &t).is_err());
        assert!(v(1).open("a", "garbage").is_err());
    }
    #[test]
    fn key_file_created_0600_and_reused() {
        let d = std::env::temp_dir().join(format!("gc-vault-{}", std::process::id()));
        let a = Vault::load_or_create(&d).unwrap().seal("n", "v").unwrap();
        assert_eq!(Vault::load_or_create(&d).unwrap().open("n", &a).unwrap(), "v");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.join(KEY_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(d).ok();
    }
}
