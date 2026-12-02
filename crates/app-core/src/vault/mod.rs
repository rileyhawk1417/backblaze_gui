//! T009 — Credential vault (D4): secrets live in the OS keyring when one is
//! present, in a passphrase-encrypted file when it is not, and nowhere at all
//! when the user kept the connection loose.
//!
//! Laws:
//! - **No plaintext in the DB.** `connections` carries `key_id` (an
//!   identifier, never secret) and no credential column; the vault keys the
//!   `app_key` by connection id.
//!   [`tests::stored_secret_never_reaches_the_db_file`] proves it at the byte
//!   level.
//! - **The vault stores only the app key.** Restore enumerates candidates
//!   from DB rows and asks the vault for each one's secret.
//! - **Keyring first — probe, don't assume.** [`KeyringVault::available`]
//!   reads a probe entry: `NoEntry` means the store answers; platform
//!   failure / locked storage means degraded.
//! - **Degraded mode is loud, never silent** (D4): [`open_vault`] returns
//!   [`VaultOpen::degraded`]; nothing in app-core swallows it. Surfacing it
//!   in the UI is T012 slice-3, and must ship before the fallback becomes
//!   user-visible in production.
//! - **Loose connections are slice-1 behavior**: memory-only, and they do
//!   not auto-resume after a restart (T011 caveat, user-approved
//!   2026-12-02). The UI states this when the user declines to save.
//! - **Crypto**: argon2id KDF + chacha20poly1305 — no hand-rolled
//!   primitives.

use std::fmt;
use std::path::PathBuf;

use crate::connection::{Connection, ConnectionError};
use crate::db::{ConnectionRow, Database};

pub mod file;
#[cfg(test)]
mod tests;

/// File fallback sits in its own file; re-exported so consumers reach every
/// D4 backend through one module.
pub use file::FileVault;

/// Service tag for every keyring entry the app creates.
pub const SERVICE_NAME: &str = "backblaze-gui";

/// Probe entry read by [`KeyringVault::available`] — never written to.
const PROBE_USER: &str = "probe";

fn entry_user_of(connection_id: &str) -> String {
    format!("connection:{connection_id}")
}

/// Vault failures. Hand-rolled impls: the taxonomy is small and app-core
/// deliberately stays dependency-light on top of `rusqlite`/`b2-client`.
#[derive(Debug)]
pub enum VaultError {
    /// Platform keyring failure (locked store, missing service, ...).
    Keyring(String),
    /// No keyring and no fallback configured — saving must stay loud.
    Unavailable,
    /// KDF/decryption failure, including the wrong-passphrase case.
    Crypto(String),
    /// Filesystem error.
    Io(std::io::Error),
    /// Vault file structure/JSON is unreadable (never silently ignored).
    Format(String),
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VaultError::Keyring(msg) => write!(f, "keyring failure: {msg}"),
            VaultError::Unavailable => {
                write!(f, "no credential storage available (loose connection)")
            }
            VaultError::Crypto(msg) => write!(f, "vault crypto failure: {msg}"),
            VaultError::Io(e) => write!(f, "vault file IO failure: {e}"),
            VaultError::Format(msg) => write!(f, "vault file unreadable: {msg}"),
        }
    }
}

impl std::error::Error for VaultError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            VaultError::Io(e) => Some(e),
            _ => None,
        }
    }
}

/// Secret storage keyed by connection id. Object-safe so [open_vault] can
/// hand the bridge one `Box<dyn SecretVault>` regardless of backend.
pub trait SecretVault: Send + Sync {
    /// Save or overwrite. Must fail loud when no storage can hold the secret.
    fn store(&self, connection_id: &str, app_key: &str) -> Result<(), VaultError>;
    /// `Ok(None)` when the connection has no saved secret (loose).
    fn fetch(&self, connection_id: &str) -> Result<Option<String>, VaultError>;
    /// Delete a saved secret; deleting an absent one is still success.
    fn delete(&self, connection_id: &str) -> Result<(), VaultError>;
}

/// Primary backend (D4): one keyring entry per connection under
/// [`SERVICE_NAME`], e.g. `backblaze-gui/connection:<id>`.
pub struct KeyringVault;

impl KeyringVault {
    /// Probe the default platform credential store with a read of a
    /// nonexistent entry. `NoEntry` proves the store answers; platform
    /// failure / no storage access means the app must degrade.
    pub fn available() -> bool {
        let outcome = match keyring::Entry::new(SERVICE_NAME, PROBE_USER) {
            Ok(entry) => entry.get_password(),
            Err(keyring::Error::PlatformFailure(_)) | Err(keyring::Error::NoStorageAccess(_)) => {
                return false;
            }
            // Construction-only quirks (encoding/length) don't imply the
            // store is unusable for well-formed names we generate.
            Err(_) => return true,
        };
        !matches!(
            outcome,
            Err(keyring::Error::PlatformFailure(_)) | Err(keyring::Error::NoStorageAccess(_))
        )
    }
}

impl SecretVault for KeyringVault {
    fn store(&self, connection_id: &str, app_key: &str) -> Result<(), VaultError> {
        let entry = keyring::Entry::new(SERVICE_NAME, &entry_user_of(connection_id))
            .map_err(|e| VaultError::Keyring(e.to_string()))?;
        entry
            .set_password(app_key)
            .map_err(|e| VaultError::Keyring(e.to_string()))
    }

    fn fetch(&self, connection_id: &str) -> Result<Option<String>, VaultError> {
        let entry = keyring::Entry::new(SERVICE_NAME, &entry_user_of(connection_id))
            .map_err(|e| VaultError::Keyring(e.to_string()))?;
        match entry.get_password() {
            Ok(password) => Ok(Some(password)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(VaultError::Keyring(e.to_string())),
        }
    }

    fn delete(&self, connection_id: &str) -> Result<(), VaultError> {
        let entry = keyring::Entry::new(SERVICE_NAME, &entry_user_of(connection_id))
            .map_err(|e| VaultError::Keyring(e.to_string()))?;
        match entry.delete_credential() {
            Ok(()) => Ok(()),
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(VaultError::Keyring(e.to_string())),
        }
    }
}

/// Placeholder when nothing can hold secrets ([open_vault] with no keyring
/// and no fallback passphrase). Fetches are empty; saves are loud errors so
/// the "keep connection loose" UX is the only way forward.
#[derive(Debug, Default)]
pub struct NullVault;

impl SecretVault for NullVault {
    fn store(&self, _connection_id: &str, _app_key: &str) -> Result<(), VaultError> {
        Err(VaultError::Unavailable)
    }

    fn fetch(&self, _connection_id: &str) -> Result<Option<String>, VaultError> {
        Ok(None)
    }

    fn delete(&self, _connection_id: &str) -> Result<(), VaultError> {
        Ok(())
    }
}

/// Backend selection plus D4's loud-degraded report.
pub struct VaultOpen {
    pub vault: Box<dyn SecretVault>,
    /// Set ONLY when the keyring was unavailable and we fell back. Consumers
    /// (bridge/UI from T012 slice-3) must surface it — never treat as noise.
    pub degraded: Option<String>,
}

/// Select the D4 backend: keyring when present, else the passphrase file
/// fallback when a passphrase was supplied, else the null vault (loose-only).
pub fn open_vault(fallback_path: PathBuf, fallback_passphrase: Option<String>) -> VaultOpen {
    if KeyringVault::available() {
        return VaultOpen {
            vault: Box::new(KeyringVault),
            degraded: None,
        };
    }
    match fallback_passphrase {
        Some(passphrase) => VaultOpen {
            vault: Box::new(file::FileVault::open(&fallback_path, passphrase)),
            degraded: Some(
                "OS keyring unavailable — using a passphrase-encrypted file vault".to_string(),
            ),
        },
        None => VaultOpen {
            vault: Box::new(NullVault),
            degraded: Some(
                "OS keyring unavailable and no fallback configured — connections stay loose"
                    .to_string(),
            ),
        },
    }
}

/// Failures of the restore path ([saved_credential] and friends).
#[derive(Debug)]
pub enum RestoreError {
    /// No such connection, or the row exists but no secret is saved (loose).
    NotSaved,
    Vault(VaultError),
    Db(rusqlite::Error),
    /// Live re-authorization failed (network, rejection, ...).
    Auth(ConnectionError),
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RestoreError::NotSaved => write!(f, "connection has no saved credential"),
            RestoreError::Vault(e) => write!(f, "vault: {e}"),
            RestoreError::Db(e) => write!(f, "database: {e}"),
            RestoreError::Auth(e) => write!(f, "re-authentication failed: {e:?}"),
        }
    }
}

impl std::error::Error for RestoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RestoreError::Vault(e) => Some(e),
            RestoreError::Db(e) => Some(e),
            _ => None,
        }
    }
}

impl From<VaultError> for RestoreError {
    fn from(e: VaultError) -> Self {
        RestoreError::Vault(e)
    }
}

impl From<rusqlite::Error> for RestoreError {
    fn from(e: rusqlite::Error) -> Self {
        RestoreError::Db(e)
    }
}

/// DB row + vault secret for one saved connection — the offline-testable
/// seam of restore. `Ok(None)` = loose connection (nothing to restore).
pub fn saved_credential(
    db: &Database,
    vault: &dyn SecretVault,
    connection_id: &str,
) -> Result<Option<(ConnectionRow, String)>, RestoreError> {
    let row = db
        .list_connections()?
        .into_iter()
        .find(|row| row.id == connection_id)
        .ok_or(RestoreError::NotSaved)?;
    let app_key = vault.fetch(connection_id)?.ok_or(RestoreError::NotSaved)?;
    Ok(Some((row, app_key)))
}

/// Re-authorize one saved connection from DB references + vault secret.
/// A live-network operation (untestable offline by design).
pub fn restore_connection(
    db: &Database,
    vault: &dyn SecretVault,
    connection_id: &str,
) -> Result<Connection, RestoreError> {
    let (row, app_key) =
        saved_credential(db, vault, connection_id)?.ok_or(RestoreError::NotSaved)?;
    Connection::connect(&row.key_id, &app_key).map_err(RestoreError::Auth)
}

/// One restored connection row with its live re-auth outcome.
type RestoredConnections = Vec<(ConnectionRow, Result<Connection, RestoreError>)>;

/// Re-authorize every saved connection after process start. Loose rows are
/// skipped (they are loose by choice); vault and auth failures surface as
/// per-row errors — never silently dropped.
pub fn restore_saved_connections(
    db: &Database,
    vault: &dyn SecretVault,
) -> Result<RestoredConnections, RestoreError> {
    Ok(db
        .list_connections()?
        .into_iter()
        .filter_map(|row| match vault.fetch(&row.id) {
            Ok(Some(app_key)) => {
                let result = Connection::connect(&row.key_id, &app_key).map_err(RestoreError::Auth);
                Some((row, result))
            }
            Ok(None) => None,
            Err(e) => Some((row, Err(RestoreError::Vault(e)))),
        })
        .collect())
}
