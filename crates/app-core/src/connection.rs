//! Connection facade — app-core's session lifecycle over `b2-client`.
//!
//! Slice-1 of T012: the bridge drives this through plain FRB thread-pool
//! calls, so the facade is **synchronous** and owns the process' tokio
//! runtime (async reqwest needs a live reactor; FRB v2.13 does not provide
//! one — the official FRB pattern is app-owned runtime + `block_on`).
//!
//! Standing laws:
//! 1. ONE runtime for the process. A `reqwest` client pins its connection
//!    pool to the runtime that executed the first request — a fresh runtime
//!    per call would shred pooling and any keep-alive. `OnceLock`, never
//!    re-created.
//! 2. Never `block_on` from inside an async context (it panics). The T010
//!    engine gets its own tokio-native path instead of calling this facade.
//! 3. The session owns re-auth/backoff (slice-3 client policies). The facade
//!    adds no HTTP logic of its own — forwarding only.
//!
//! Types crossing the FFI boundary get mirrored as bridge DTOs (numbers law:
//! `u64` stays `u64` → Dart `BigInt`; no truncation). Raw b2-client types
//! are app-core-internal; the bridge maps them.

use std::sync::Arc;
use std::sync::OnceLock;

use b2_client::error::B2Error;
use b2_client::session::B2Session;
use b2_client::types::buckets::BucketInfo;
use b2_client::types::buckets::LifecycleRule;
use b2_client::types::files::{
    FileInfo, ListFileNamesResponse, ListFileVersionsResponse, ListFilesParams,
};
use tokio::runtime::Runtime;

use crate::engine_surface::TransferEngine;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();
pub(crate) fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("app-core: global tokio runtime must build")
    })
}

/// app-core's connection-surface taxonomy — the T007 b2-client taxonomy
/// carried as app-core's own type so downstream layers (bridge, engine) map
/// from THIS, never from b2-client directly. Variants mirror `B2Error` 1:1.
#[derive(Debug, Clone)]
pub enum ConnectionError {
    /// B2 answered with an error body (or the client synthesized one).
    B2 {
        status: u16,
        code: String,
        message: String,
        retry_after: Option<u64>,
    },
    /// Transport failure: connection/timeout/TLS — no b2 body existed.
    Transport { message: String },
    /// Wire contract violation. b2-client law: fails loud, never guesses.
    InvalidResponse { what: String },
}

impl From<B2Error> for ConnectionError {
    fn from(err: B2Error) -> Self {
        match err {
            B2Error::B2 {
                status,
                code,
                message,
                retry_after,
            } => ConnectionError::B2 {
                status,
                code,
                message,
                retry_after,
            },
            B2Error::Http(e) => ConnectionError::Transport {
                message: e.to_string(),
            },
            B2Error::InvalidResponse { what } => ConnectionError::InvalidResponse {
                what: what.to_string(),
            },
        }
    }
}

/// What a successful `authorize` looked like — the UI's connection card.
/// URLs and capabilities are display/decision data; key material is NOT here
/// (vault debt: T009 owns where credentials live).
#[derive(Debug, Clone)]
pub struct ConnectionProfile {
    pub account_id: String,
    pub api_url: String,
    pub s3_api_url: String,
    pub download_url: String,
    /// `allowed.capabilities` from the authorize response — the b2-side grant
    /// set. This is what the connection can actually DO; display it.
    pub allowed_capabilities: Vec<String>,
    /// Restricted-key scope from `allowed`: the one bucket this key works
    /// with. `None` = the key reaches every bucket on the account.
    /// `allowed_bucket_ids` mirrors the live v4 wire shape (`allowed.buckets`
    /// array, null for an unscoped key); `bucket_id`/`bucket_name` are the
    /// documented single-bucket fields, kept as shape tolerance.
    pub allowed_bucket_id: Option<String>,
    pub allowed_bucket_name: Option<String>,
    pub allowed_bucket_ids: Vec<String>,
}

impl ConnectionProfile {
    /// T028 slice 2: managing the trash lifecycle rule rides
    /// `b2_update_bucket` — needs the `writeBuckets` grant on the key.
    /// WITHOUT it: loud read-only fallback (observe the observed rule;
    /// the UI says "managed in the web console"), never silent pretend.
    pub fn can_write_buckets(&self) -> bool {
        self.allowed_capabilities
            .iter()
            .any(|c| c == "writeBuckets")
    }
}

/// Page of file names in a bucket + the two-cursor... no: names list uses
/// ONE cursor (`nextFileName`). Versions listing (two cursors) is a later
/// slice; this facade stays at the shell's needs.
#[derive(Debug, Clone)]
pub struct FileListing {
    pub files: Vec<FileInfo>,
    pub next_file_name: Option<String>,
}

/// Download of one file version, bytes + the identity headers worth showing.
#[derive(Debug, Clone)]
pub struct DownloadPayload {
    pub file_name: String,
    pub content_sha1: String,
    pub data: Vec<u8>,
}

/// One live B2 connection. `Clone` is deliberately absent — copying a
/// connection would hand out key-bearing session state; the bridge owns one
/// handle per connection. The session IS shared (`session()` gives an
/// `Arc<B2Session>`) so engine jobs (T010 slice-2 transport) and the shell's
/// synchronous path ride the same session — re-auth lands once, for both.
pub struct Connection {
    session: Arc<B2Session>,
}

impl Connection {
    /// Shared handle onto the live session (see struct doc): register it
    /// with a [`crate::transport::Connections`] under the engine's
    /// connection id and transport ops resolve to this live session.
    /// Deliberately does not expose credentials — key handling stays inside
    /// the session.
    pub fn session(&self) -> Arc<B2Session> {
        Arc::clone(&self.session)
    }

    /// `b2_authorize_account` behind a synchronous block; every later call
    /// reuses the session (and its auto-reauth per slice-3 policy).
    pub fn connect(key_id: &str, app_key: &str) -> Result<Self, ConnectionError> {
        let session = Arc::new(
            runtime()
                .block_on(B2Session::authorize(key_id, app_key))
                .map_err(ConnectionError::from)?,
        );
        Ok(Self { session })
    }

    pub fn profile(&self) -> Result<ConnectionProfile, ConnectionError> {
        // StorageApi/account_id are lock snapshots (infallible) — no `?`.
        let api = runtime().block_on(self.session.storage_api());
        Ok(ConnectionProfile {
            account_id: runtime().block_on(self.session.account_id()),
            api_url: api.api_url.clone(),
            s3_api_url: api.s3_api_url.clone(),
            download_url: api.download_url.clone(),
            allowed_capabilities: api.allowed.capabilities.clone(),
            allowed_bucket_id: api.allowed.bucket_id.clone(),
            allowed_bucket_name: api.allowed.bucket_name.clone(),
            allowed_bucket_ids: api.allowed.buckets.clone().unwrap_or_default(),
        })
    }

    /// All buckets the key can see (v0: no type filter, no paging — the
    /// account count is small; grow-then-split when it matters).
    pub fn list_buckets(&self) -> Result<Vec<BucketInfo>, ConnectionError> {
        let res = runtime().block_on(self.session.list_buckets(None))?;
        Ok(res.buckets)
    }

    /// One bucket's full shape via the retired-`b2_get_bucket` wire law
    /// (T028 slice 1: list with the `bucketId` filter, unwrap, synth 404).
    pub fn get_bucket(&self, bucket_id: &str) -> Result<BucketInfo, ConnectionError> {
        Ok(runtime().block_on(self.session.get_bucket(bucket_id))?)
    }

    /// `b2_update_bucket` — lifecycle rules only. The caller passes a
    /// COMPLETE list: the wire treats a present array as replacement, not
    /// a patch ([`crate::trash::next_lifecycle_rules`] builds it).
    pub fn update_bucket_lifecycle(
        &self,
        bucket_id: &str,
        rules: Vec<LifecycleRule>,
    ) -> Result<BucketInfo, ConnectionError> {
        Ok(runtime().block_on(self.session.update_bucket_lifecycle(bucket_id, rules))?)
    }

    /// T028 slice 4 — flip the trash rule and report the OBSERVED purge
    /// days (`None` = off). The capability gate lives at the bridge seam
    /// (read-only fallback law: the UI never silently pretends to write);
    /// this composition assumes an authorized caller (the frontend's only
    /// path routes through the bridge).
    pub fn set_recycle(
        &self,
        bucket_id: &str,
        enabled: bool,
    ) -> Result<Option<u32>, ConnectionError> {
        let bucket = self.get_bucket(bucket_id)?;
        let rules = crate::trash::next_lifecycle_rules(
            bucket.lifecycle_rules.as_deref().unwrap_or(&[]),
            enabled,
        );
        let updated = self.update_bucket_lifecycle(bucket_id, rules)?;
        Ok(crate::trash::observed_recycle_days(
            updated.lifecycle_rules.as_deref().unwrap_or(&[]),
        ))
    }

    /// `b2_list_file_names` — one page. The caller drives pagination by
    /// passing back `listing.next_file_name` as `start_file_name`.
    pub fn list_files(
        &self,
        bucket_id: &str,
        prefix: Option<String>,
        start_file_name: Option<String>,
        max_file_count: Option<u32>,
    ) -> Result<FileListing, ConnectionError> {
        let params = ListFilesParams {
            start_file_name,
            start_file_id: None,
            max_file_count,
            prefix,
        };
        let res: ListFileNamesResponse =
            runtime().block_on(self.session.list_file_names(bucket_id, &params))?;
        Ok(FileListing {
            files: res.files,
            next_file_name: res.next_file_name,
        })
    }

    /// A blocking page-fetch closure over the live session, for the deep
    /// search worker thread (T018 tier 3): pages the bucket's FULL key
    /// space (no prefix) at `PAGE_SIZE`, blocking on the shared runtime
    /// exactly like `list_files`. Clones only the session Arc — the key
    /// law holds (`Connection` itself is never copied).
    pub fn deep_fetcher(
        &self,
        bucket_id: String,
    ) -> impl FnMut(Option<String>) -> Result<crate::browse::WalkPage, crate::browse::BrowseError>
           + Send
           + 'static {
        let session = Arc::clone(&self.session);
        let bucket = bucket_id;
        move |start| {
            let params = ListFilesParams {
                start_file_name: start,
                start_file_id: None,
                max_file_count: Some(crate::browse::PAGE_SIZE),
                prefix: None,
            };
            let res: ListFileNamesResponse = runtime()
                .block_on(session.list_file_names(bucket.as_str(), &params))
                .map_err(ConnectionError::from)
                .map_err(crate::browse::BrowseError::from)?;
            Ok(crate::browse::WalkPage {
                entries: res
                    .files
                    .into_iter()
                    .map(|f| crate::browse::WalkEntry {
                        key: f.file_name,
                        file_id: f.file_id,
                        content_length: f.content_length,
                        content_sha1: f.content_sha1,
                        content_type: f.content_type,
                        upload_timestamp: f.upload_timestamp,
                        // `FileInfo.action` is the hide-marker tell.
                        action: f.action,
                    })
                    .collect(),
                next_file_name: res.next_file_name,
            })
        }
    }

    /// `b2_list_file_versions` — one page (TWO cursors; versions paginate by
    /// name AND id because names repeat). The caller drives pagination.
    pub fn list_file_versions(
        &self,
        bucket_id: &str,
        prefix: Option<String>,
        start_file_name: Option<String>,
        start_file_id: Option<String>,
        max_file_count: Option<u32>,
    ) -> Result<ListFileVersionsResponse, ConnectionError> {
        let params = ListFilesParams {
            start_file_name,
            start_file_id,
            max_file_count,
            prefix,
        };
        let res: ListFileVersionsResponse =
            runtime().block_on(self.session.list_file_versions(bucket_id, &params))?;
        Ok(res)
    }

    /// Small-file upload (`b2_get_upload_url` + `b2_upload_file`). Fresh
    /// upload token per call — the slice-3 reuse policy is a b2-client
    /// concern, not the facade's.
    pub fn upload_small(
        &self,
        bucket_id: &str,
        file_name: &str,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<FileInfo, ConnectionError> {
        runtime()
            .block_on(async {
                let up = self.session.get_upload_url(bucket_id).await?;
                self.session
                    .upload_file(&up, file_name, content_type, data)
                    .await
            })
            .map_err(ConnectionError::from)
    }

    /// One version by id, whole body in memory (the future engine streams;
    /// the shell's download needs fit today's slice).
    pub fn download_bytes(&self, file_id: &str) -> Result<DownloadPayload, ConnectionError> {
        let dl = runtime().block_on(self.session.download_file_by_id(file_id))?;
        Ok(DownloadPayload {
            file_name: dl.file_name,
            content_sha1: dl.content_sha1,
            data: dl.bytes,
        })
    }
}

/// What one `forget_connection` did, step by step. Partial failure is LOUD:
/// `warnings` carries what could not complete; the best-effort sequence
/// still continues (detach → vault → db), so a half-forgotten state is
/// visible instead of half-silent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ForgetOutcome {
    /// An engine session was attached under this connection id and is now
    /// unregistered (in-flight jobs on it fail loud by the detach law).
    pub detached_session: bool,
    /// No secret remains for this connection (vault “absent = success”).
    pub secret_gone: bool,
    /// Saved-profile rows removed from the db (0 = already absent — quiet).
    pub rows_deleted: usize,
    /// Per-step failures the UI must surface; empty = clean forget.
    pub warnings: Vec<String>,
}

/// The T013 forget seam (design law, `2f9bd78`): ONE rust op = detach (if
/// attached) → vault delete → db row delete. The UI never orchestrates
/// cross-store deletes (a crash between three dart calls would leave a
/// half-forgotten connection).
///
/// Deletion is DEVICE-LOCAL: this never calls a B2 key-deletion API —
/// Backblaze keeps the key, the device forgets it, so restricted keys stay
/// manageable from the UI.
///
/// `engine`/`attached` are both-optional on purpose: forgetting an
/// unattached connection (fresh boot) skips step 1 quietly.
pub fn forget_connection(
    engine: Option<&Arc<TransferEngine>>,
    attached: Option<crate::engine::ConnectionId>,
    vault: &dyn crate::vault::SecretVault,
    db: &crate::db::Database,
    connection_id: &str,
) -> ForgetOutcome {
    let mut out = ForgetOutcome::default();
    if let (Some(engine), Some(id)) = (engine, attached) {
        out.detached_session = engine.detach_session(id).is_some();
    }
    match vault.delete(connection_id) {
        Ok(()) => out.secret_gone = true,
        Err(e) => out.warnings.push(format!(
            "the key could not be removed from this device's secure storage: {e}"
        )),
    }
    match db.delete_connection(connection_id) {
        Ok(n) => out.rows_deleted = n,
        Err(e) => out
            .warnings
            .push(format!("the saved profile could not be removed: {e}")),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::ConnectionRow;
    use crate::engine_surface::TransferEngine;
    use crate::test_support::auth_shell;
    use crate::vault::NullVault;

    use b2_client::session::B2Session;

    fn row(id: &str) -> ConnectionRow {
        ConnectionRow {
            id: id.into(),
            display_name: "Main account".into(),
            key_id: "0024a1b3c9d7e5f8".into(),
            api_url: "https://api000.backblazeb2.com".into(),
            download_url: "https://f000.backblazeb2.com".into(),
            bucket_id: "4_zfake1".into(),
            bucket_name: "dev-bucket".into(),
            last_authorized: "2026-12-05T00:00:00Z".into(),
        }
    }

    fn engine_with_attached() -> (Arc<TransferEngine>, crate::engine::ConnectionId) {
        let engine = TransferEngine::spawn(
            crate::engine::RetryPolicy {
                max_attempts: 1,
                ..crate::engine::RetryPolicy::default()
            },
            crate::engine::BudgetConfig::default(),
            64,
        );
        let auth = auth_shell();
        let id = engine.attach_session(Arc::new(B2Session::from_auth(
            "test-key",
            "test-app-key",
            auth,
        )));
        (engine, id)
    }

    /// Clean forget of a loose connection: vault gone, row gone, no noise.
    #[test]
    fn forget_loose_connection_is_quiet_and_complete() {
        let db = crate::db::Database::open_in_memory().expect("db");
        db.upsert_connection(&row("conn-1")).expect("row");
        let out = forget_connection(None, None, &NullVault, &db, "conn-1");
        assert!(out.secret_gone);
        assert_eq!(out.rows_deleted, 1);
        assert!(out.warnings.is_empty());
        assert!(!out.detached_session);
        assert!(db.list_connections().expect("list").is_empty());
    }

    /// Forgetting an ATTACHED connection detaches first — the session is
    /// unregistered and a second detach finds nothing.
    #[test]
    fn forget_detaches_attached_session_first() {
        let db = crate::db::Database::open_in_memory().expect("db");
        db.upsert_connection(&row("conn-1")).expect("row");
        let (engine, id) = engine_with_attached();
        let out = forget_connection(Some(&engine), Some(id), &NullVault, &db, "conn-1");
        assert!(out.detached_session);
        assert!(out.secret_gone);
        assert_eq!(out.rows_deleted, 1);
        assert!(out.warnings.is_empty());
        assert!(engine.detach_session(id).is_none(), "already unregistered");
        // An UNATTACHED id detaches quietly (absence is not a warning).
        let out2 = forget_connection(Some(&engine), None, &NullVault, &db, "conn-1");
        assert!(!out2.detached_session);
        assert!(out2.warnings.is_empty());
        assert_eq!(out2.rows_deleted, 0, "row already gone — still quiet");
    }

    /// Loud-on-partial law: a vault failure carries a warning AND the
    /// sequence still continues (the db row is still removed — best-effort
    /// order detach → vault → db).
    #[test]
    fn forget_is_loud_when_vault_fails_but_still_best_effort() {
        struct FailingVault;
        impl crate::vault::SecretVault for FailingVault {
            fn store(&self, _: &str, _: &str) -> Result<(), crate::vault::VaultError> {
                Err(crate::vault::VaultError::Unavailable)
            }
            fn fetch(&self, _: &str) -> Result<Option<String>, crate::vault::VaultError> {
                Ok(None)
            }
            fn delete(&self, _: &str) -> Result<(), crate::vault::VaultError> {
                Err(crate::vault::VaultError::Keyring("locked".into()))
            }
        }
        let db = crate::db::Database::open_in_memory().expect("db");
        db.upsert_connection(&row("conn-1")).expect("row");
        let out = forget_connection(None, None, &FailingVault, &db, "conn-1");
        assert!(!out.secret_gone);
        assert_eq!(out.warnings.len(), 1);
        assert!(out.warnings[0].contains("secure storage"));
        assert_eq!(out.rows_deleted, 1, "db step still ran");
    }

    /// T028 slice 2: the recycle-bin rule gate — exact wire grant string.
    #[test]
    fn write_buckets_capability_reads_the_wire_grant() {
        let mk = |caps: &[&str]| ConnectionProfile {
            account_id: "acct".into(),
            api_url: "https://api".into(),
            s3_api_url: "https://s3".into(),
            download_url: "https://dl".into(),
            allowed_capabilities: caps.iter().map(|c| c.to_string()).collect(),
            allowed_bucket_id: None,
            allowed_bucket_name: None,
            allowed_bucket_ids: vec![],
        };
        assert!(mk(&["listBuckets", "writeBuckets"]).can_write_buckets());
        assert!(!mk(&["listFiles", "readBucketEncryption"]).can_write_buckets());
    }

    /// Forgetting something never saved: everything absent — quiet success,
    /// no warnings, zero rows (the UI can call without pre-checking).
    #[test]
    fn forget_absent_everything_is_still_quiet_success() {
        let db = crate::db::Database::open_in_memory().expect("db");
        let out = forget_connection(None, None, &NullVault, &db, "ghost");
        assert!(out.secret_gone);
        assert_eq!(out.rows_deleted, 0);
        assert!(out.warnings.is_empty());
    }

    /// Law 1: the runtime is a process singleton (same handle twice).
    /// (Network behavior is the live gate — slice evidence via the running
    /// shell, not unit tests against the real API.)
    #[test]
    fn runtime_is_singleton() {
        assert!(std::ptr::eq(runtime(), runtime()));
    }
}
