//! `app-core` — platform-neutral application core: transfer engine, DB,
//! credentials vault, events, connection management, capabilities config.
//!
//! Consumed by `bridge` (FFI/Dart), the future CLI (T027), and — on Android —
//! a Kotlin foreground service host (T022). Nothing here may depend on any UI
//! framework (plan §4; D2 core-as-a-service invariant lives in the engine).

pub mod app_dirs;
pub mod browse;
pub mod capabilities;
pub mod config;
pub mod connection;
pub mod db;
pub mod deep_search;
pub mod engine;
pub mod engine_surface;
pub mod error_sentences;
pub mod search;
pub mod transport;
pub mod trash;
pub mod vault;
pub mod versions;

pub use capabilities::AppCapabilities;
pub use connection::{
    Connection, ConnectionError, ConnectionProfile, DownloadPayload, FileListing,
};
pub use engine::{EngineHandle, JobSpec, PayloadSource, RetryPolicy, TransferOpExecutor};
pub use engine_surface::{
    EngineFacadeError, EventCallback, TransferEngine, engine as transfer_engine,
};
pub use transport::{Connections, TransportExecutor};
pub use vault::{
    FileVault, KeyringVault, NullVault, RestoreError, SecretVault, VaultError, VaultOpen,
    open_vault, restore_connection, restore_saved_connections, saved_credential,
};

/// Test-only helpers (cfg'd out of release builds). `auth_shell` decodes a
/// minimal authorize shape (same pattern as b2-client's mock tests) —
/// sessions built from it never make wire calls in tests.
#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, MutexGuard, OnceLock};

    use b2_client::types::auth::AuthAccount;

    pub fn auth_shell() -> AuthAccount {
        serde_json::from_str(
            r#"{"accountId":"acc-shell","authorizationToken":"shell-token",
                "applicationKeyExpirationTimestamp":null,
                "apiInfo":{"storageApi":{"apiUrl":"https://api.example.test",
                "downloadUrl":"https://dl.example.test","s3ApiUrl":"https://s3.example.test",
                "absoluteMinimumPartSize":5000000,"recommendedPartSize":100000000,
                "allowed":{"capabilities":["listKeys"],"buckets":[],"namePrefix":null}}}}"#,
        )
        .expect("auth shell shape decodes")
    }

    /// ONE throwaway data dir for the whole test process, pointed at the
    /// shared-db singleton before its first open. Engine-surface tests seed
    /// `4_zz_*` rows — they must NEVER land in the developer's real app.db.
    /// Call this first in any test/helper that reaches `shared_db()`.
    pub(crate) fn test_data_dir() -> &'static Path {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(|| {
            let dir = std::env::temp_dir().join(format!("b2ui-test-data-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("throwaway shared-db dir for surface tests");
            crate::db::SharedDb::point_tests_at(&dir);
            dir
        })
    }

    /// Process-wide serialization for tests that boot engines against the
    /// shared-db singleton (bitten 2026-12-08: parallel boot-repair passes
    /// raced a ledger assert — skipped children vanished between two reads
    /// of the same row). Engine-surface tests hold this for their whole
    /// body; a millisecond of serialization must always beat a flake.
    pub(crate) fn engine_test_lock() -> MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().expect("engine test lock poisoned")
    }

    /// Zero the shared-db singleton's transfer tables. Companion of the
    /// T016 registry repair: a boot replays persisted batch children that
    /// never became durable, so an engine boot in tests must start from
    /// empty transfer tables or a PRIOR test's persisted batch comes back
    /// as live jobs (schedule-dependent; flaked 2026-12-09 in
    /// `planned_download_all_skipped_enqueues_nothing`).
    pub(crate) fn wipe_engine_transfer_tables() {
        test_data_dir();
        crate::db::shared_db()
            .with_sql(|db| db.wipe_transfer_tables())
            .expect("wipe transfer tables in the shared-db singleton");
    }
}
