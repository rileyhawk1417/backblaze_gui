//! T012 slice 3 — the vault surface: saved connections across launches.
//!
//! D4 laws honored here:
//! - **The connect form hands key material to the vault** — `save_connection`
//!   persists the metadata row (T006 schema) and the secret (T009 vault),
//!   keyed by connection id. The connection id IS the `key_id`: the
//!   credential is the connection, so re-connecting the same key upserts
//!   one row instead of accumulating ghosts.
//! - **Degraded mode is loud, never silent.** `vault_status` reports the
//!   backend + fallback requirements before any save; every save outcome
//!   carries the degraded notice; restoring with no usable vault fails
//!   with a named reason instead of pretending the connection was loose.
//! - **Save order: row first, then secret.** A failure in between leaves a
//!   secretless row (harmless — restore skips it) instead of an orphaned
//!   secret in the keyring pointing at a vanished row.
//! - **Restore failures keep the T007 taxonomy**: a bad saved key surfaces
//!   as the `B2 {status, code, ...}` variant, not a flattened local error.
//!
//! One process-global [`VaultCore`] (mirrors `get_transfer_engine`): the DB
//! and the opened vault backend are process state, not per-handle state.
//! FRB-facing fns stay thin — the row/secret pairing lives in
//! `app-core::vault` (its own suite there).

use std::sync::OnceLock;
use std::sync::{Arc, Mutex, MutexGuard};

use app_core::app_dirs::app_data_dir;
use app_core::connection::{ForgetOutcome, forget_connection as core_forget};
use app_core::db::{ConnectionRow, DbAccessError, shared_db};
use app_core::engine_surface::engine as engine_singleton;
use app_core::vault::{
    FileVault, KeyringVault, RestoreError, SecretVault, VaultError, VaultOpen, open_vault,
    restore_connection as core_restore_connection,
};

use super::app_surface::{BridgeError, ConnectionHandle};

/// The process-global vault+db state. Dart grabs [`VaultHandle`] clones of
/// the same [`Arc`]; the opened backend and DB are shared, never duplicated.
struct VaultCore {
    opened: Mutex<Option<OpenedVault>>,
}

struct OpenedVault {
    vault: Box<dyn SecretVault>,
    degraded: Option<String>,
    /// Probe result at open time — decides restore/lock behavior.
    keyring: bool,
    /// True once a FileVault is actually open (passphrase supplied).
    file_unlocked: bool,
}

static VAULT: OnceLock<Arc<VaultCore>> = OnceLock::new();

/// The ONE vault surface for the process: paths from [`app_core::app_dirs`],
/// DB + backend opened lazily on first use.
#[flutter_rust_bridge::frb(opaque)]
pub struct VaultHandle {
    core: Arc<VaultCore>,
}

pub fn get_vault() -> VaultHandle {
    VaultHandle {
        core: Arc::clone(VAULT.get_or_init(|| {
            Arc::new(VaultCore {
                opened: Mutex::new(None),
            })
        })),
    }
}

/// Backend report — probe-only, no DB, no secrets. Dart banners from
/// `degraded` and shows the passphrase field when `passphrase_required`.
#[flutter_rust_bridge::frb(sync)]
pub fn vault_status() -> VaultStatusDto {
    if KeyringVault::available() {
        return VaultStatusDto {
            backend: "keyring".to_string(),
            degraded: None,
            passphrase_required: false,
        };
    }
    VaultStatusDto {
        backend: "file".to_string(),
        degraded: Some(
            "OS keyring unavailable — saved connections will use a passphrase-encrypted file vault"
                .to_string(),
        ),
        passphrase_required: true,
    }
}

#[derive(Debug, Clone)]
pub struct VaultStatusDto {
    /// `"keyring"` when the platform store answers, `"file"` for the
    /// passphrase-encrypted fallback.
    pub backend: String,
    /// D4 loud-degraded notice (non-null exactly when the keyring is absent).
    pub degraded: Option<String>,
    /// True when saving/restoring needs the fallback passphrase supplied.
    pub passphrase_required: bool,
}

impl VaultHandle {
    /// Persist the live connection: metadata row + vault secret, keyed by
    /// id = key id. Only ever called on explicit user opt-in (the UI's
    /// "save for next launch" switch).
    pub fn save_connection(
        &self,
        handle: &ConnectionHandle,
        key_id: String,
        app_key: String,
        display_name: Option<String>,
        fallback_passphrase: Option<String>,
    ) -> Result<SaveOutcomeDto, BridgeError> {
        if key_id.trim().is_empty() || app_key.is_empty() {
            return Err(BridgeError::Local {
                message: "cannot save a connection without key id and app key".to_string(),
            });
        }
        let profile = handle.inner.profile()?;
        let row = ConnectionRow {
            id: key_id.clone(),
            display_name: display_name.unwrap_or_else(|| key_id.clone()),
            key_id: key_id.clone(),
            api_url: profile.api_url,
            download_url: profile.download_url,
            // Account-scoped connect: bucket context stays empty until a
            // bucket-scoped save exists (T013+).
            bucket_id: String::new(),
            bucket_name: String::new(),
            last_authorized: String::new(),
        };

        // Row first (module laws above): a vault failure after this leaves
        // a secretless row, never an orphaned secret.
        shared_db()
            .with_sql(|db| db.upsert_connection(&row))
            .map_err(db_access)?;
        let opened_guard = ensure_opened(&self.core, fallback_passphrase.as_ref())?;
        let opened = opened_guard.as_ref().expect("opened vault just ensured");
        let degraded = opened.degraded.clone();
        if let Err(e) = opened.vault.store(&key_id, &app_key) {
            // Compensate the row so nothing dangles silently.
            if let Err(comp) = shared_db().with_sql(|db| db.delete_connection(&key_id)) {
                eprintln!("vault save compensation delete failed: {comp:?}");
            }
            return Err(map_vault_error(e));
        }
        shared_db()
            .with_sql(|db| db.mark_authorized(&key_id, &rfc3339_now()))
            .map_err(db_access)?;
        Ok(SaveOutcomeDto {
            connection_id: key_id,
            display_name: row.display_name,
            degraded,
        })
    }

    /// Saved rows (metadata only — secrets are never listed).
    pub fn list_saved_connections(&self) -> Result<Vec<SavedConnectionDto>, BridgeError> {
        let rows = shared_db()
            .with_sql(|db| db.list_connections())
            .map_err(db_access)?;
        Ok(rows
            .into_iter()
            .map(|row| SavedConnectionDto {
                connection_id: row.id,
                display_name: row.display_name,
                key_id: row.key_id,
                api_url: row.api_url,
                download_url: row.download_url,
                last_authorized: row.last_authorized,
                bucket_name: row.bucket_name,
            })
            .collect())
    }

    /// Re-authorize a saved connection from DB references + vault secret.
    /// Returns a live [`ConnectionHandle`] — Dart treats the result exactly
    /// like a manual connect (profile → buckets → engine attach).
    pub fn restore_connection(
        &self,
        connection_id: String,
    ) -> Result<ConnectionHandle, BridgeError> {
        let opened_guard = ensure_opened(&self.core, None)?;
        let opened = opened_guard.as_ref().expect("opened vault just ensured");
        if !opened.keyring && !opened.file_unlocked {
            return Err(BridgeError::Local {
                message: "saved connections cannot be restored — OS keyring unavailable and no \
                          fallback passphrase has been provided"
                    .to_string(),
            });
        }
        let vault_ref = opened.vault.as_ref();
        let connection = shared_db()
            .with(|db| core_restore_connection(db, vault_ref, &connection_id))
            .map_err(|e| match e {
                // A bad saved key keeps its B2 taxonomy (status/code/retry).
                DbAccessError::Inner(RestoreError::Auth(conn_err)) => BridgeError::from(conn_err),
                DbAccessError::Inner(other) => map_restore_error(other),
                DbAccessError::Open(m) => BridgeError::Local {
                    message: format!("app database: {m}"),
                },
                DbAccessError::Poisoned => BridgeError::Local {
                    message: "shared database lock poisoned".to_string(),
                },
            })?;
        // Stamp the restore moment — best record a launch actually used it.
        shared_db()
            .with_sql(|db| db.mark_authorized(&connection_id, &rfc3339_now()))
            .map_err(db_access)?;
        Ok(ConnectionHandle { inner: connection })
    }

    /// Forget one saved connection — the T013 SEAM as one rust op:
    /// detach (if this connection is the live one) → vault delete → row
    /// delete, best-effort order, LOUD on partial failure (the returned
    /// outcome carries per-step warnings). Deletion is device-local: it
    /// never calls a B2 key-deletion API — Backblaze keeps the key, this
    /// device forgets it.
    ///
    /// `engine_connection_id` arrives only when Dart knows this saved
    /// connection is the live one (the attach call returned that id to
    /// Dart). A stale/absent id detaches quietly — absence is fine.
    pub fn forget_connection(
        &self,
        connection_id: String,
        engine_connection_id: Option<u64>,
    ) -> Result<ForgetOutcomeDto, BridgeError> {
        let opened_guard = ensure_opened(&self.core, None)?;
        let opened = opened_guard.as_ref().expect("opened vault just ensured");
        let vault_ref = opened.vault.as_ref();
        let engine = engine_connection_id.is_some().then(|| engine_singleton());
        let outcome = shared_db()
            .with(|db| {
                Ok::<_, String>(core_forget(
                    engine,
                    engine_connection_id,
                    vault_ref,
                    db,
                    &connection_id,
                ))
            })
            .map_err(db_access)?;
        Ok(ForgetOutcomeDto::from(outcome))
    }
}

/// What one forget did (bridge mirror of the app-core seam outcome).
/// Partial failure is LOUD: `warnings` names each step that could not
/// complete; empty = clean forget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgetOutcomeDto {
    /// The engine registration for this connection was dropped (it was
    /// the live connection).
    pub detached_session: bool,
    /// No secret remains (vault "absent = success").
    pub secret_gone: bool,
    /// Saved-profile rows removed (0 = already absent — quiet).
    pub rows_deleted: u64,
    pub warnings: Vec<String>,
}

impl From<ForgetOutcome> for ForgetOutcomeDto {
    fn from(o: ForgetOutcome) -> Self {
        ForgetOutcomeDto {
            detached_session: o.detached_session,
            secret_gone: o.secret_gone,
            rows_deleted: o.rows_deleted as u64,
            warnings: o.warnings,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SaveOutcomeDto {
    pub connection_id: String,
    pub display_name: String,
    /// Loud-degraded notice when this save had to open the fallback vault.
    pub degraded: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SavedConnectionDto {
    pub connection_id: String,
    pub display_name: String,
    pub key_id: String,
    pub api_url: String,
    pub download_url: String,
    pub last_authorized: String,
    /// The bound bucket's name — the S3 typed-confirmation word when a
    /// bucket is bound (friendly-name fallback otherwise).
    pub bucket_name: String,
}

fn db_local<D: std::fmt::Display>(e: D) -> BridgeError {
    BridgeError::Local {
        message: format!("local database failure: {e}"),
    }
}

fn map_vault_error(e: VaultError) -> BridgeError {
    let message = match &e {
        VaultError::Unavailable => {
            "no credential storage available — enable an OS keyring or supply the \
             fallback passphrase (the connection stays loose)"
                .to_string()
        }
        other => other.to_string(),
    };
    BridgeError::Local { message }
}

fn map_restore_error(e: RestoreError) -> BridgeError {
    let message = match e {
        RestoreError::NotSaved => {
            "connection has no saved credential (it was kept loose)".to_string()
        }
        other => other.to_string(),
    };
    BridgeError::Local { message }
}

/// One open per process; once open, stays open. A locked (no keyring, no
/// passphrase) vault upgrades to FileVault the moment a passphrase arrives.
fn ensure_opened<'a>(
    core: &'a VaultCore,
    passphrase: Option<&String>,
) -> Result<MutexGuard<'a, Option<OpenedVault>>, BridgeError> {
    let mut opened = core.opened.lock().map_err(mutex_poisoned)?;
    if opened.is_none() {
        let path = app_data_dir()
            .map_err(|e| BridgeError::Local {
                message: format!("app data directory: {e}"),
            })?
            .join("credentials.enc");
        let VaultOpen { vault, degraded } = open_vault(path, passphrase.cloned());
        let keyring = KeyringVault::available();
        let file_unlocked = !keyring && passphrase.is_some();
        *opened = Some(OpenedVault {
            vault,
            degraded,
            keyring,
            file_unlocked,
        });
    } else if let Some(state) = opened.as_mut()
        && !state.keyring
        && !state.file_unlocked
        && let Some(pass) = passphrase
    {
        let path = app_data_dir()
            .map_err(|e| BridgeError::Local {
                message: format!("app data directory: {e}"),
            })?
            .join("credentials.enc");
        state.vault = Box::new(FileVault::open(&path, pass.clone()));
        state.degraded =
            Some("OS keyring unavailable — using a passphrase-encrypted file vault".to_string());
        state.file_unlocked = true;
    }
    Ok(opened)
}

/// Shared-db access failure → loud Local error; rusqlite failures keep the
/// existing "local database failure" text (db_local).
fn db_access(e: DbAccessError<String>) -> BridgeError {
    match e {
        DbAccessError::Open(m) => BridgeError::Local {
            message: format!("app database: {m}"),
        },
        DbAccessError::Poisoned => BridgeError::Local {
            message: "shared database lock poisoned".to_string(),
        },
        DbAccessError::Inner(sql) => db_local(sql),
    }
}

fn mutex_poisoned<T>(_: T) -> BridgeError {
    BridgeError::Local {
        message: "vault surface mutex poisoned".to_string(),
    }
}

/// RFC 3339 UTC now, std-only (Hinnant civil-from-days; no chrono dep).
pub(crate) fn rfc3339_now() -> String {
    rfc3339_utc(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    )
}

/// RFC 3339 for `secs` since the epoch (always `Z`-suffixed UTC).
pub(crate) fn rfc3339_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // civil_from_days (Howard Hinnant, public domain): days → y/m/d.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    let (h, mi, s) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_core::ConnectionError;

    #[test]
    fn rfc3339_utc_nails_epoch_and_leap_and_2038() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        // 951_782_400 = 2000-02-29 (leap day)
        assert_eq!(rfc3339_utc(951_782_400), "2000-02-29T00:00:00Z");
        // 2_145_916_800 = 2038-01-01 — plain boundary year
        assert_eq!(rfc3339_utc(2_145_916_800), "2038-01-01T00:00:00Z");
        // 2_147_483_647 = 2038-01-19T03:14:07Z — the 32-bit wall clock edge
        assert_eq!(rfc3339_utc(2_147_483_647), "2038-01-19T03:14:07Z");
        // sub-day remainders carry into the clock fields
        assert_eq!(rfc3339_utc(86_399), "1970-01-01T23:59:59Z");
        assert_eq!(rfc3339_utc(86_400 + 3_600), "1970-01-02T01:00:00Z");
    }

    #[test]
    fn vault_status_reports_the_probe_honestly() {
        let status = vault_status();
        let keyring = KeyringVault::available();
        assert_eq!(
            status.backend == "keyring",
            keyring,
            "backend must mirror the live probe"
        );
        assert_eq!(status.degraded.is_some(), !keyring);
        assert_eq!(status.passphrase_required, !keyring);
    }

    #[test]
    fn vault_and_restore_errors_map_to_loud_local_messages() {
        match map_vault_error(VaultError::Unavailable) {
            BridgeError::Local { message } => {
                assert!(message.contains("no credential storage available"));
                assert!(message.contains("fallback passphrase"));
            }
            other => panic!("expected Local, got {other:?}"),
        }
        match map_vault_error(VaultError::Crypto("bad".to_string())) {
            BridgeError::Local { message } => assert!(message.contains("bad")),
            other => panic!("expected Local, got {other:?}"),
        }
        match map_restore_error(RestoreError::NotSaved) {
            BridgeError::Local { message } => {
                assert!(message.contains("kept loose"));
            }
            other => panic!("expected Local, got {other:?}"),
        }
    }

    #[test]
    fn forget_outcome_dtos_mirror_the_seam_loudly() {
        let dto = ForgetOutcomeDto::from(ForgetOutcome {
            detached_session: true,
            secret_gone: false,
            rows_deleted: 1,
            warnings: vec!["vault would not release the key".to_string()],
        });
        assert!(dto.detached_session);
        assert!(!dto.secret_gone);
        assert_eq!(dto.rows_deleted, 1);
        assert_eq!(dto.warnings, vec!["vault would not release the key"]);
        let clean = ForgetOutcomeDto::from(ForgetOutcome::default());
        assert_eq!(clean.rows_deleted, 0);
        assert!(!clean.detached_session);
        assert!(clean.warnings.is_empty());
        assert!(
            !clean.secret_gone,
            "default = nothing attempted, not a clean forget"
        );
    }

    #[test]
    fn auth_failures_keep_the_b2_taxonomy_through_restore() {
        let err = BridgeError::from(ConnectionError::B2 {
            status: 401,
            code: "unauthorized".to_string(),
            message: "wrong key".to_string(),
            retry_after: None,
        });
        assert!(matches!(err, BridgeError::B2 { status: 401, .. }));
    }
}
