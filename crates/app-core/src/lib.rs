//! `app-core` — platform-neutral application core: transfer engine, DB,
//! credentials vault, events, connection management, capabilities config.
//!
//! Consumed by `bridge` (FFI/Dart), the future CLI (T027), and — on Android —
//! a Kotlin foreground service host (T022). Nothing here may depend on any UI
//! framework (plan §4; D2 core-as-a-service invariant lives in the engine).

pub mod app_dirs;
pub mod browse;
pub mod capabilities;
pub mod connection;
pub mod db;
pub mod engine;
pub mod engine_surface;
pub mod error_sentences;
pub mod transport;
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
}
