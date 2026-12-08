//! T012 slice-1 — the production data surface over app-core.
//!
//! Layering (`D1`): this crate never touches `b2-client` directly. Every
//! function here forwards to [`app_core::connection::Connection`] and maps
//! the result into flat DTOs that FRB can carry. Three standing laws:
//!
//! 1. **No internal Rust types leak.** Bridge-owned structs/enums only; core
//!    types are mirrored, never re-exported.
//! 2. **Numbers law** (T002 friction note applied): sizes/timestamps stay
//!    `u64` → Dart `BigInt`. No u32 truncation games.
//! 3. **Errors cross as the T007 taxonomy.** One sealed enum
//!    ([`BridgeError`]); a mapped variant carries the b2 status/code/message,
//!    transport and contract failures get their own variants.

use app_core::{AppCapabilities, Connection, ConnectionError, DownloadPayload, FileListing};

/// The process' capability preset (D6 plumbing) — now crossing the REAL type.
/// Capabilities are config, not state: `#[frb(sync)]`.
#[flutter_rust_bridge::frb(sync)]
pub fn get_app_capabilities() -> AppCapabilitiesDto {
    AppCapabilitiesDto::from(AppCapabilities::default())
}

/// T022 s1 — the android data-dir seam. The host (Dart boot, before any
/// db/vault use) sends its app-private files dir; app-core serves every
/// data-root consumer (`app.db`, the vault fallback file) under it from
/// then on. Same-path re-sets are accepted (hot restart); a conflicting
/// second root is a loud error at the boundary, never a silent re-point.
pub fn set_data_root(dir: String) -> Result<(), BridgeError> {
    let path = std::path::PathBuf::from(&dir);
    if !path.is_absolute() {
        return Err(BridgeError::Local {
            message: format!("data root must be absolute, got \"{dir}\""),
        });
    }
    app_core::app_dirs::set_app_data_root(&path).map_err(|e| BridgeError::Local {
        message: format!("set data root: {e}"),
    })?;
    Ok(())
}

/// D2.a item 1 — global panic hook → logcat. Panics are caught at the FRB
/// boundary (T002 spike, boundary-panic probe), but caught means silent
/// unless something speaks. This hook prints a stable marker first so a
/// `logcat | grep rust-panic` sees every Rust panic that ever ran, service
/// or app, then chains the platform default (test output keeps its shape).
/// Idempotent: install is OnceLock'd, repeat calls are a no-op returning
/// Ok — boot ordering (Dart calls this right after RustLib.init) must not
/// depend on which surface reaches it first.
#[flutter_rust_bridge::frb(sync)]
pub fn install_panic_hook() -> Result<(), BridgeError> {
    let _ = PANIC_HOOK.get_or_init(|| {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            #[cfg(target_os = "android")]
            // SAFETY: both CString values are valid nul-terminated utf8 (a
            // payload's interior NULs are replaced first — a hook that
            // panics aborts the process, so this path must be panic-free
            // short of allocation failure), and the C-variadic print gets
            // a matching "%s".
            unsafe {
                let tag = std::ffi::CString::new("b2bridge")
                    .expect("log tag is a literal");
                let msg = std::ffi::CString::new(
                    format!("[rust-panic] {info}").replace('\0', "\u{2400}"),
                )
                .expect("interior nuls stripped above");
                android_log_sys::__android_log_print(
                    android_log_sys::LogPriority::ERROR as android_log_sys::c_int,
                    tag.as_ptr(),
                    b"%s\0".as_ptr() as *const android_log_sys::c_char,
                    msg.as_ptr(),
                );
            }
            #[cfg(not(target_os = "android"))]
            eprintln!("[rust-panic] {info}");
            default_hook(info);
        }));
    });
    Ok(())
}

static PANIC_HOOK: std::sync::OnceLock<()> = std::sync::OnceLock::new();

/// One UTC day of app-counted wire usage (T030 s1). B2 exposes no usage or
/// caps API for normal accounts — this is what THE APP sent, additive per
/// completed settle (the db layer's ledger law; absent day = no traffic).
/// Bytes ride `u64` → Dart `BigInt` (law 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageDayDto {
    /// `YYYY-MM-DD` (UTC). The card renders it verbatim when needed.
    pub day: String,
    pub upload_bytes: u64,
    pub download_bytes: u64,
    /// Server-side copies (copy/move + trash parking) — no download
    /// bandwidth, still wire traffic worth showing.
    pub copy_bytes: u64,
    /// Keys permanently deleted that day (one emptied key = one object).
    pub deleted_objects: u64,
    pub updated_at_utc: String,
}

/// Recent usage days, newest first. Reads the app database directly —
/// durable like history; never needs a live connection.
pub fn usage_days(days: u32) -> Vec<UsageDayDto> {
    let rows = app_core::db::shared_db()
        .with_sql(|db| db.usage_days(days))
        .unwrap_or_else(|e| {
            // Best-effort by law (mirrors list_transfer_history): a broken
            // db yields an empty card, never a wedged UI.
            eprintln!("usage_days read failed: {e}");
            Vec::new()
        });
    rows.into_iter()
        .map(|r| UsageDayDto {
            day: r.day,
            upload_bytes: r.upload_bytes,
            download_bytes: r.download_bytes,
            copy_bytes: r.copy_bytes,
            deleted_objects: r.deleted_objects,
            updated_at_utc: r.updated_at_utc,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppCapabilitiesDto {
    pub multi_connection: bool,
    pub version_management: bool,
    pub permanent_delete: bool,
    pub sharing_links: bool,
    pub deep_search: bool,
}

impl From<AppCapabilities> for AppCapabilitiesDto {
    fn from(c: AppCapabilities) -> Self {
        Self {
            multi_connection: c.multi_connection,
            version_management: c.version_management,
            permanent_delete: c.permanent_delete,
            sharing_links: c.sharing_links,
            deep_search: c.deep_search,
        }
    }
}

/// The boundary error taxonomy. FRB turns the variants into a Dart sealed
/// class; the shell matches on them for user-facing messages.
#[derive(Debug, Clone)]
pub enum BridgeError {
    /// B2 answered with an error body (or the client synthesized one).
    B2 {
        status: u16,
        code: String,
        message: String,
        retry_after: Option<u64>,
    },
    /// Transport: connection refused/timeout/TLS — no b2 body existed.
    Transport { message: String },
    /// Wire contract violation (b2-client law: fails loud, never guesses).
    InvalidResponse { what: String },
    /// Local, pre-wire failure — caller input or disk (unknown engine
    /// connection, missing source file, part-plan rejection). No server was
    /// involved; retrying does not apply.
    Local { message: String },
}

impl From<ConnectionError> for BridgeError {
    fn from(err: ConnectionError) -> Self {
        match err {
            ConnectionError::B2 {
                status,
                code,
                message,
                retry_after,
            } => BridgeError::B2 {
                status,
                code,
                message,
                retry_after,
            },
            ConnectionError::Transport { message } => BridgeError::Transport { message },
            ConnectionError::InvalidResponse { what } => BridgeError::InvalidResponse { what },
        }
    }
}

/// Opaque Rust-side live connection. Dart holds the handle; fields stay
/// private (D2/T002 crossing 6: lifecycle is explicit, dispose triggers Rust
/// drop). `inner` is `pub(crate)` so sibling bridge api modules (engine
/// surface) can reach the session-accessor chain without importing anything.
#[flutter_rust_bridge::frb(opaque)]
pub struct ConnectionHandle {
    pub(crate) inner: Connection,
}

impl ConnectionHandle {
    /// `b2_authorize_account` + session establishment. Dev creds arrive as
    /// arguments (env-var prefill at the Dart side); the T009 vault replaces
    /// this handoff later.
    pub fn connect(key_id: String, app_key: String) -> Result<ConnectionHandle, BridgeError> {
        let inner = Connection::connect(&key_id, &app_key)?;
        Ok(Self { inner })
    }

    /// Display/decision snapshot of the succeeded authorize.
    pub fn profile(&self) -> Result<ConnectionProfileDto, BridgeError> {
        let p = self.inner.profile()?;
        Ok(ConnectionProfileDto {
            account_id: p.account_id,
            api_url: p.api_url,
            s3_api_url: p.s3_api_url,
            download_url: p.download_url,
            allowed_capabilities: p.allowed_capabilities,
            allowed_bucket_id: p.allowed_bucket_id,
            allowed_bucket_name: p.allowed_bucket_name,
            allowed_bucket_ids: p.allowed_bucket_ids,
        })
    }

    pub fn list_buckets(&self) -> Result<Vec<BucketDto>, BridgeError> {
        // One profile snapshot carries the whole list's write-gate truth —
        // it is connection-scoped, not bucket-scoped. Profiles are lock
        // snapshots (cheap); failure errors loud via `?`.
        let can_write = self.inner.profile()?.can_write_buckets();
        let buckets = self.inner.list_buckets()?;
        Ok(buckets
            .into_iter()
            .map(|b| BucketDto {
                bucket_id: b.bucket_id,
                bucket_name: b.bucket_name,
                bucket_type: b.bucket_type,
                recycle_days: b
                    .lifecycle_rules
                    .as_deref()
                    .and_then(app_core::trash::observed_recycle_days),
                can_write_buckets: can_write,
            })
            .collect())
    }

    /// T028 slice 4: flip the trash rule ON/OFF and answer the observed
    /// new state. Without `writeBuckets` this refuses loud — the UI law
    /// is the read-only fallback ("managed in the web console"), never a
    /// silent pretend-write.
    pub fn set_recycle(
        &self,
        bucket_id: String,
        enabled: bool,
    ) -> Result<RecycleRuleDto, BridgeError> {
        if !self.inner.profile()?.can_write_buckets() {
            return Err(BridgeError::Local {
                message: "this key can't change bucket settings — the recycle rule is \
                          managed in the web console"
                    .to_owned(),
            });
        }
        let recycle_days = self.inner.set_recycle(&bucket_id, enabled)?;
        Ok(RecycleRuleDto { recycle_days })
    }

    /// One names-page. `bucket_id` required; pass start_file_name back from
    /// [`FileListingDto::next_file_name`] to walk pages.
    pub fn list_files(
        &self,
        bucket_id: String,
        prefix: Option<String>,
        start_file_name: Option<String>,
        max_file_count: Option<u32>,
    ) -> Result<FileListingDto, BridgeError> {
        let listing: FileListing =
            self.inner
                .list_files(&bucket_id, prefix, start_file_name, max_file_count)?;
        Ok(FileListingDto {
            files: listing
                .files
                .into_iter()
                .map(|f| FileSummaryDto {
                    file_id: f.file_id,
                    file_name: f.file_name,
                    content_length: f.content_length,
                    content_type: f.content_type,
                    content_sha1: f.content_sha1,
                    upload_timestamp_ms: f.upload_timestamp,
                })
                .collect(),
            next_file_name: listing.next_file_name,
        })
    }

    /// Small-file upload (whole body in memory; the streaming engine is
    /// T010/T011, not this).
    pub fn upload_small(
        &self,
        bucket_id: String,
        file_name: String,
        content_type: String,
        data: Vec<u8>,
    ) -> Result<UploadReceiptDto, BridgeError> {
        let info = self
            .inner
            .upload_small(&bucket_id, &file_name, &content_type, data)?;
        Ok(UploadReceiptDto {
            file_id: info.file_id,
            file_name: info.file_name,
            content_length: info.content_length,
            content_sha1: info.content_sha1,
        })
    }

    pub fn download_bytes(&self, file_id: String) -> Result<DownloadDto, BridgeError> {
        let DownloadPayload {
            file_name,
            content_sha1,
            data,
        } = self.inner.download_bytes(&file_id)?;
        Ok(DownloadDto {
            file_name,
            content_sha1,
            data,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ConnectionProfileDto {
    pub account_id: String,
    pub api_url: String,
    pub s3_api_url: String,
    pub download_url: String,
    pub allowed_capabilities: Vec<String>,
    /// Restricted-key scope: `Some`/non-empty = the bucket(s) this key works
    /// with; empty = the key reaches every bucket on the account. `ids` is
    /// the live v4 wire shape (`allowed.buckets`); `id`/`name` are the
    /// documented single-bucket fields, kept as shape tolerance.
    pub allowed_bucket_id: Option<String>,
    pub allowed_bucket_name: Option<String>,
    pub allowed_bucket_ids: Vec<String>,
}

/// Buckets as the sidebar/list needs them. Deliberately NOT the full
/// `BucketInfo`: options/cors/replication are feature-slice data, not shell
/// data (grow-then-split when a feature needs them).
#[derive(Debug, Clone)]
pub struct BucketDto {
    pub bucket_id: String,
    pub bucket_name: String,
    pub bucket_type: String,
    /// T028 slice 4: the OBSERVED trash rule — `Some(purge days after
    /// hiding)` when the recycle bin is on for this bucket, `None` when
    /// off. Always observed truth, never remembered state.
    pub recycle_days: Option<u32>,
    /// Whether THIS connection's key holds `writeBuckets` — the recycle
    /// toggle is writable only when true; otherwise the UI disables loud
    /// ("managed in the web console"), never silently.
    pub can_write_buckets: bool,
}

/// T028 slice 4: answer of a recycle flip — the OBSERVED new state.
#[derive(Debug, Clone)]
#[flutter_rust_bridge::frb]
pub struct RecycleRuleDto {
    /// `Some(N)` = rule present with N purge-days; `None` = off.
    pub recycle_days: Option<u32>,
}

/// File listing entry + the single cursor this page shape has.
#[derive(Debug, Clone)]
pub struct FileSummaryDto {
    pub file_id: String,
    pub file_name: String,
    pub content_length: u64,
    pub content_type: String,
    /// Listing-provided digest — engine downloads verify against it (T004).
    pub content_sha1: String,
    pub upload_timestamp_ms: u64,
}

#[derive(Debug, Clone)]
pub struct FileListingDto {
    pub files: Vec<FileSummaryDto>,
    pub next_file_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UploadReceiptDto {
    pub file_id: String,
    pub file_name: String,
    pub content_length: u64,
    pub content_sha1: String,
}

#[derive(Debug, Clone)]
pub struct DownloadDto {
    pub file_name: String,
    pub content_sha1: String,
    pub data: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps() -> AppCapabilities {
        AppCapabilities::default()
    }

    #[test]
    fn capabilities_dto_mirrors_core() {
        let c = caps();
        let dto = AppCapabilitiesDto::from(c);
        assert_eq!(dto.multi_connection, c.multi_connection);
        assert_eq!(dto.version_management, c.version_management);
        assert_eq!(dto.permanent_delete, c.permanent_delete);
        assert_eq!(dto.sharing_links, c.sharing_links);
        assert_eq!(dto.deep_search, c.deep_search);
    }

    #[test]
    fn core_error_maps_field_for_field() {
        let err = ConnectionError::B2 {
            status: 401,
            code: "unauthorized".into(),
            message: "wrong key".into(),
            retry_after: None,
        };
        match BridgeError::from(err) {
            BridgeError::B2 {
                status,
                code,
                message,
                retry_after,
            } => {
                assert_eq!(status, 401);
                assert_eq!(code, "unauthorized");
                assert_eq!(message, "wrong key");
                assert_eq!(retry_after, None);
            }
            other => panic!("expected B2 variant, got {other:?}"),
        }
    }

    #[test]
    fn panic_hook_installs_idempotently_and_boundaries_stay_catchable() {
        // Install twice: the second call rides the OnceLock and is a no-op
        // (boot-ordering law: whichever surface gets there first wins).
        install_panic_hook().expect("first install ok");
        install_panic_hook().expect("second install ok — idempotent");
        // The chained default keeps the boundary behaviour exactly as the
        // T002 spike proved it: panics stay catchable, process stays up.
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            super::super::boundary_lab::panic_step,
        ));
        assert!(
            caught.is_err(),
            "boundary panic must remain catchable after the hook installs"
        );
    }

    #[test]
    fn set_data_root_law_relative_loud_rejects() {
        // Relative path: loud at this seam (the host must not be able to
        // accidentally point the whole app at a cwd-relative dir).
        let err = set_data_root("relative/dir".to_string()).unwrap_err();
        match err {
            BridgeError::Local { message } => assert!(message.starts_with("data root must be absolute, got"),
                "{message}"),
            other => panic!("expected Local variant, got {other:?}"),
        }
    }

    #[test]
    fn transport_and_contract_errors_map() {
        let transport = BridgeError::from(ConnectionError::Transport {
            message: "conn refused".into(),
        });
        assert!(matches!(transport, BridgeError::Transport { .. }));
        let contract = BridgeError::from(ConnectionError::InvalidResponse {
            what: "missing header".into(),
        });
        match contract {
            BridgeError::InvalidResponse { what } => assert_eq!(what, "missing header"),
            other => panic!("expected InvalidResponse variant, got {other:?}"),
        }
    }
}
