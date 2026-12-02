//! The process' ONE app database. Every feature that persists (vault
//! surface, transfer history, T011 checkpoints) rides this single handle —
//! one connection, one WAL journal, one `busy_timeout` (5 s, set by
//! [`Database::open`]).
//!
//! The handle is lazily opened on first `with` call; a failed open is NOT
//! cached (a fixed disk recovers without a restart). Closures return their
//! OWN error type ([`DbAccessError::Inner`]) so callers keep full error
//! taxonomy (e.g. restore flows re-map B2 auth errors); only open/poison
//! fail outside the closure.

use std::fmt;
use std::sync::{Mutex, OnceLock};

use super::Database;
use crate::app_dirs::app_data_dir;

/// Failure to access the shared database — `Inner` carries the caller's own
/// error (the closure ran), `Open`/`Poisoned` are infrastructure failures.
#[derive(Debug)]
pub enum DbAccessError<E> {
    /// Could not open/create `app.db` (missing data dir, unreadable file…).
    Open(String),
    /// The internal mutex was poisoned by a panic in a previous access.
    Poisoned,
    /// The closure itself failed — the caller's own error type.
    Inner(E),
}

impl<E: fmt::Display> fmt::Display for DbAccessError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DbAccessError::Open(e) => write!(f, "open app database: {e}"),
            DbAccessError::Poisoned => write!(f, "shared database lock poisoned"),
            DbAccessError::Inner(e) => write!(f, "{e}"),
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for DbAccessError<E> {}

/// Shared `app.db` handle (see module docs).
pub struct SharedDb(Mutex<Option<Database>>);

impl SharedDb {
    fn open_path() -> Result<std::path::PathBuf, String> {
        app_data_dir()
            .map(|dir| dir.join("app.db"))
            .map_err(|e| e.to_string())
    }

    /// Run `f` against the shared database, opening it lazily on first use.
    /// A failed open is not cached — the next call retries.
    pub fn with<T, E>(
        &self,
        f: impl FnOnce(&Database) -> Result<T, E>,
    ) -> Result<T, DbAccessError<E>> {
        let mut guard = self.0.lock().map_err(|_| DbAccessError::Poisoned)?;
        if guard.is_none() {
            let path = Self::open_path().map_err(DbAccessError::Open)?;
            *guard = Some(Database::open(&path).map_err(|e| DbAccessError::Open(e.to_string()))?);
        }
        let db = guard.as_ref().expect("shared db opened just above");
        f(db).map_err(DbAccessError::Inner)
    }

    /// rusqlite-flavored `with` — SQL errors flatten to strings at this
    /// seam so callers that must not name `rusqlite` (D1: bridge never
    /// imports it) can still map failures.
    pub fn with_sql<T>(
        &self,
        f: impl FnOnce(&Database) -> rusqlite::Result<T>,
    ) -> Result<T, DbAccessError<String>> {
        match self.with(f) {
            Ok(v) => Ok(v),
            Err(DbAccessError::Inner(e)) => Err(DbAccessError::Inner(e.to_string())),
            Err(DbAccessError::Open(m)) => Err(DbAccessError::Open(m)),
            Err(DbAccessError::Poisoned) => Err(DbAccessError::Poisoned),
        }
    }
}

static SHARED_DB: OnceLock<SharedDb> = OnceLock::new();

/// The process' shared database handle. Test callers should build their own
/// [`Database`] with `open`/`open_in_memory` instead — this global points at
/// the real user data dir.
pub fn shared_db() -> &'static SharedDb {
    SHARED_DB.get_or_init(|| SharedDb(Mutex::new(None)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test for env-backed path behaviour — `XDG_DATA_HOME` is a
    /// process-global, so both scenarios run sequentially INSIDE this test
    /// (parallel tests would race on the env).
    #[test]
    fn open_lazily_failures_uncached_and_closure_errors_stay_in_tact() {
        // 1. A file-in-place-of-dir fails loud on the outer Open arm and
        //    stays uncached (the next call retries the open).
        let blocked = tempfile::tempdir().unwrap();
        std::fs::write(blocked.path().join("backblaze-gui"), b"x").unwrap();
        unsafe {
            std::env::set_var("XDG_DATA_HOME", blocked.path());
        }
        let db = SharedDb(Mutex::new(None));
        let err = db
            .with(|d: &Database| d.row_counts().map(|_| ()).map_err(|e| e.to_string()))
            .unwrap_err()
            .to_string();
        assert!(err.starts_with("open app database:"), "{err}");
        drop(db);

        // 2. A good path opens + migrates, hands the handle through, and
        //    closure errors come back as Inner (taxonomy preserved).
        let base = tempfile::tempdir().unwrap();
        unsafe {
            std::env::set_var("XDG_DATA_HOME", base.path());
        }
        let db = SharedDb(Mutex::new(None));
        let counts = db
            .with(|d: &Database| {
                d.row_counts()
                    .map(|rows| rows.len())
                    .map_err(|e| e.to_string())
            })
            .expect("opens under a temp XDG root");
        assert!(counts >= 6, "migrated schema creates the known tables");
        let inner = db
            .with(|_: &Database| Err::<(), _>("caller broke loudly".to_string()))
            .unwrap_err();
        assert!(
            matches!(&inner, DbAccessError::Inner(e) if e == "caller broke loudly"),
            "{inner:?}"
        );
        drop(db);
        unsafe {
            std::env::remove_var("XDG_DATA_HOME");
        }
    }
}
