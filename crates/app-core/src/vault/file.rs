//! `FileVault` — D4's fallback store for machines without the Secret
//! Service: every saved `app_key` lives in ONE chacha20poly1305 file whose
//! key never exists anywhere but in memory (derived from the master
//! passphrase with argon2id). Every construction of this vault is a
//! degraded condition and must be surfaced (see the mod laws).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use argon2::Argon2;
use chacha20poly1305::aead::rand_core::{OsRng, RngCore};
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};

use super::SecretVault;
use super::VaultError;

const MAGIC: &[u8; 9] = b"B2GVAULT1";
const SALT_LEN: usize = 16;
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const HEADER_LEN: usize = MAGIC.len() + SALT_LEN + NONCE_LEN;

/// Decrypted vault payload: the header salt plus the connection→app-key map.
type SavedMap = ([u8; SALT_LEN], HashMap<String, String>);

/// One encrypted map file. Whole-file read/modify/write with an atomic
/// rename; the argon2 key is derived once and cached while the header salt
/// stays the same (argon2 is deliberately expensive).
pub struct FileVault {
    path: PathBuf,
    passphrase: String,
    derived: Mutex<Option<([u8; SALT_LEN], [u8; KEY_LEN])>>,
}

impl FileVault {
    /// Bind a fallback vault at `path`. Nothing touches the disk until the
    /// first operation; a missing file reads as an empty map.
    pub fn open(path: &Path, passphrase: String) -> FileVault {
        FileVault {
            path: path.to_path_buf(),
            passphrase,
            derived: Mutex::new(None),
        }
    }

    /// Derive (or reuse the cached) chacha key for the header salt.
    fn key_for(&self, salt: &[u8; SALT_LEN]) -> Result<[u8; KEY_LEN], VaultError> {
        let mut guard = self
            .derived
            .lock()
            .map_err(|_| VaultError::Crypto("vault key cache mutex poisoned".to_string()))?;
        if let Some((_cached_salt, key)) = guard.as_ref().filter(|e| e.0 == *salt) {
            return Ok(*key);
        }
        let mut key = [0u8; KEY_LEN];
        Argon2::default()
            .hash_password_into(self.passphrase.as_bytes(), salt, &mut key)
            .map_err(|e| VaultError::Crypto(e.to_string()))?;
        *guard = Some((*salt, key));
        Ok(key)
    }

    /// Read + decrypt the current map and its header salt. `Ok(None)` when
    /// the file does not exist (or is a 0-byte creation leftover).
    fn read(&self) -> Result<Option<SavedMap>, VaultError> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(VaultError::Io(e)),
        };
        if bytes.is_empty() {
            return Ok(None);
        }
        if bytes.len() <= HEADER_LEN || &bytes[..MAGIC.len()] != MAGIC {
            return Err(VaultError::Format(
                "missing B2GVAULT1 header (file truncated or foreign)".to_string(),
            ));
        }
        let mut salt = [0u8; SALT_LEN];
        salt.copy_from_slice(&bytes[MAGIC.len()..MAGIC.len() + SALT_LEN]);
        let nonce = Nonce::from_slice(&bytes[MAGIC.len() + SALT_LEN..HEADER_LEN]);
        let key = self.key_for(&salt)?;
        let cipher = ChaCha20Poly1305::new((&key).into());
        let plain = cipher.decrypt(nonce, &bytes[HEADER_LEN..]).map_err(|_| {
            VaultError::Crypto("decrypt failed — wrong passphrase or corrupted vault".to_string())
        })?;
        let map = serde_json::from_str(
            std::str::from_utf8(&plain)
                .map_err(|_| VaultError::Format("vault plaintext is not UTF-8".to_string()))?,
        )
        .map_err(|e| VaultError::Format(e.to_string()))?;
        Ok(Some((salt, map)))
    }

    /// Re-encrypt and atomically replace the whole map under `salt`, with a
    /// fresh nonce per write. A crash mid-write must not truncate the vault.
    fn write_with_salt(
        &self,
        salt: &[u8; SALT_LEN],
        map: &HashMap<String, String>,
    ) -> Result<(), VaultError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(VaultError::Io)?;
        }
        let plain = serde_json::to_vec(map).map_err(|e| VaultError::Format(e.to_string()))?;
        let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
        let key = self.key_for(salt)?;
        let cipher = ChaCha20Poly1305::new((&key).into());
        let ciphertext = cipher
            .encrypt(&nonce, plain.as_slice())
            .map_err(|e| VaultError::Crypto(format!("encrypt failed: {e}")))?;

        let mut bytes = Vec::with_capacity(HEADER_LEN + ciphertext.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(salt);
        bytes.extend_from_slice(nonce.as_slice());
        bytes.extend_from_slice(&ciphertext);

        let tmp = self.path.with_extension("tmp");
        fs::write(&tmp, bytes).map_err(VaultError::Io)?;
        fs::rename(&tmp, &self.path).map_err(VaultError::Io)?;
        Ok(())
    }
}

/// New-file salt mint.
fn fresh_salt() -> [u8; SALT_LEN] {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    salt
}

impl SecretVault for FileVault {
    fn store(&self, connection_id: &str, app_key: &str) -> Result<(), VaultError> {
        let (salt, mut map) = match self.read()? {
            Some((salt, map)) => (salt, map),
            None => (fresh_salt(), HashMap::new()),
        };
        map.insert(connection_id.to_string(), app_key.to_string());
        self.write_with_salt(&salt, &map)
    }

    fn fetch(&self, connection_id: &str) -> Result<Option<String>, VaultError> {
        match self.read()? {
            Some((_, map)) => Ok(map.get(connection_id).cloned()),
            None => Ok(None),
        }
    }

    fn delete(&self, connection_id: &str) -> Result<(), VaultError> {
        let Some((salt, ref mut map)) = self.read()? else {
            return Ok(());
        };
        if map.remove(connection_id).is_some() {
            self.write_with_salt(&salt, map)?;
        }
        Ok(())
    }
}
