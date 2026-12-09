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
        // Test-only redirect takes precedence: engine-surface tests share
        // the singleton, so their rows must land in a throwaway dir — the
        // kill-test isolation law, applied to in-process tests.
        #[cfg(test)]
        if let Some(parent) = TEST_DB_PARENT.lock().expect("shared db test lock").as_ref() {
            return Ok(parent.join("app.db"));
        }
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

/// Test-only parent dir override for [`Self::open_path`]. A static (not
/// env) override: `XDG_DATA_HOME` mutation races across parallel tests,
/// while this stays process-stable for the whole run.
#[cfg(test)]
static TEST_DB_PARENT: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

#[cfg(test)]
impl SharedDb {
    /// Point the shared-db path at `parent` (so the singleton opens
    /// `parent/app.db`) and forget any cached handle so the next `with`
    /// actually reopens there. Engine-surface tests keep their `4_zz_*`
    /// seeds inside a throwaway dir — the real app.db must never absorb
    /// test rows.
    pub(crate) fn point_tests_at(parent: &std::path::Path) {
        *TEST_DB_PARENT.lock().expect("shared db test lock") = Some(parent.to_path_buf());
        shared_db().forget_cached();
    }

    /// Drop any cached handle; the next `with` reopens the current path.
    pub(crate) fn forget_cached(&self) {
        *self.0.lock().expect("shared db lock") = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test for open-path behaviour — the test redirect is a
    /// process-global, so both scenarios run INSIDE this test (parallel
    /// tests would race on the override).
    #[test]
    fn open_lazily_failures_uncached_and_closure_errors_stay_in_tact() {
        // The parent override is process-wide: while we poison it, no other
        // thread may open (or re-point) the singleton — parallel boot passes
        // raced a migration into an already-migrated db ("table connections
        // already exists", bitten 2026-12-08). Hold the engine test lock.
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // Race: the parent override is process-wide (parallel boot passes
        // raced a migration into an already-migrated db, "table connections
        // already exists", bitten 2026-12-08). Hold the engine test lock.
        // THEN force the singleton open under the throwaway dir BEFORE the
        // poison phases: once a handle is cached, other threads never
        // re-open through the override, so the file-in-place-of-dir phase
        // cannot cascade open failures across the suite (flake 2026-12-09,
        // 38 parallel failures trailing this test).
        let restore = TEST_DB_PARENT.lock().unwrap().clone();
        crate::test_support::test_data_dir();
        shared_db()
            .with(|d: &Database| d.row_counts())
            .expect("singleton opens + migrates under the throwaway dir");
        // 1. A file-in-place-of-dir fails loud on the outer Open arm and
        //    stays uncached (the next call retries the open).
        let blocked = tempfile::tempdir().unwrap();
        std::fs::write(blocked.path().join("backblaze-gui"), b"x").unwrap();
        // open_path joins `app.db` onto this, and a FILE parent can only
        // fail the open (ENOTDIR).
        *TEST_DB_PARENT.lock().unwrap() = Some(blocked.path().join("backblaze-gui"));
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
        *TEST_DB_PARENT.lock().unwrap() = Some(base.path().to_path_buf());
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
        // Restore the process-wide override (surface tests re-point it at
        // their own throwaway dir; leave nothing env-shaped behind).
        *TEST_DB_PARENT.lock().unwrap() = restore;
    }
}
