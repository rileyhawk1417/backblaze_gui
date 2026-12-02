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
use b2_client::types::files::{FileInfo, ListFileNamesResponse, ListFilesParams};
use tokio::runtime::Runtime;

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
        })
    }

    /// All buckets the key can see (v0: no type filter, no paging — the
    /// account count is small; grow-then-split when it matters).
    pub fn list_buckets(&self) -> Result<Vec<BucketInfo>, ConnectionError> {
        let res = runtime().block_on(self.session.list_buckets(None))?;
        Ok(res.buckets)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Law 1: the runtime is a process singleton (same handle twice).
    /// (Network behavior is the live gate — slice evidence via the running
    /// shell, not unit tests against the real API.)
    #[test]
    fn runtime_is_singleton() {
        assert!(std::ptr::eq(runtime(), runtime()));
    }
}
