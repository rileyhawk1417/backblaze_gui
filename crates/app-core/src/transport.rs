//! Real transport (T010 slice 2) — the executor seam's `B2Session` adapter.
//!
//! Layering law (D1): the ENGINE never imports `b2-client` — THIS module is
//! the single app-core place where [`TransferOp`]s map to wire calls.
//! Payloads arrive and leave as bytes: the executor never touches the
//! filesystem (job.rs law) and never computes content hashes — the client
//! computes the `X-Bz-Content-Sha1` it must send (wire contract), and the
//! engine independently verifies every sha1 on the receipt (T004 integrity
//! law). Retry/re-auth/`Retry-After` stay inside the session (client's
//! slice-3 policies); the executor adds none.
//!
//! Connection resolution: the register/unregister surface is the adapter's
//! whole world-view. The engine's [`ConnectionId`]s are meaningless here
//! until registered; an unregistered id is a fail-loud `InvalidResponse`,
//! never a guess. `Connection` (the facade) hands out its `Arc<B2Session>`
//! so one session serves both the synchronous shell path and engine jobs.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use b2_client::large_files::UPLOAD_PART_STREAM_CHUNK;
use b2_client::session::B2Session;

use crate::ConnectionError;
use crate::engine::{
    ConnectionId, OpFuture, OpReceipt, ProgressReporter, TransferOp, TransferOpExecutor,
    UnfinishedFile,
};

/// Registry of engine-visible sessions. Cheap clones out of the lock, no
/// lock held across a network await; register/unregister are rare (connect/
/// disconnect events), reads happen per op.
#[derive(Default)]
pub struct Connections {
    sessions: RwLock<HashMap<ConnectionId, Arc<B2Session>>>,
}

impl Connections {
    pub fn new() -> Self {
        Self::default()
    }

    /// Make `id` resolvable by [`TransportExecutor`]s sharing this registry.
    pub fn register(&self, id: ConnectionId, session: Arc<B2Session>) {
        self.sessions
            .write()
            .expect("transport: connections lock")
            .insert(id, session);
    }

    /// Detach `id`: in-flight executor futures that already cloned the
    /// session keep working to completion (snapshot semantics — the engine
    /// law of attach/detach independence); NEW ops fail loud as unknown.
    pub fn unregister(&self, id: ConnectionId) -> Option<Arc<B2Session>> {
        self.sessions
            .write()
            .expect("transport: connections lock")
            .remove(&id)
    }

    /// Owned session snapshot for `id`.
    pub fn session(&self, id: ConnectionId) -> Option<Arc<B2Session>> {
        self.sessions
            .read()
            .expect("transport: connections lock")
            .get(&id)
            .cloned()
    }

    /// Registry size — for connection-card display and tests.
    pub fn len(&self) -> usize {
        self.sessions
            .read()
            .expect("transport: connections lock")
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The `TransferOpExecutor` over real `B2Session`s. Cloneable on purpose —
/// clones share the registry (sessions are `Arc`s inside).
#[derive(Clone)]
pub struct TransportExecutor {
    connections: Arc<Connections>,
}

impl TransportExecutor {
    pub fn new(connections: Arc<Connections>) -> Self {
        Self { connections }
    }

    fn session(&self, id: ConnectionId) -> Result<Arc<B2Session>, ConnectionError> {
        self.connections
            .session(id)
            .ok_or_else(|| ConnectionError::InvalidResponse {
                what: format!("connection {id} is not registered with the transport"),
            })
    }
}

impl TransferOpExecutor for TransportExecutor {
    fn execute(&self, op: TransferOp, progress: ProgressReporter) -> OpFuture {
        let executor = self.clone();
        Box::pin(async move {
            match op {
                TransferOp::UploadSmall {
                    connection_id,
                    bucket_id,
                    file_name,
                    content_type,
                    payload,
                } => {
                    let session = executor.session(connection_id)?;
                    // Fresh upload token per call — the reuse policy (slice
                    // 3) is a session/client concern, not the executor's.
                    let upload = session
                        .get_upload_url(&bucket_id)
                        .await
                        .map_err(ConnectionError::from)?;
                    let info = session
                        .upload_file(&upload, &file_name, &content_type, b2_bytes(payload))
                        .await
                        .map_err(ConnectionError::from)?;
                    Ok(OpReceipt::Uploaded {
                        file_id: info.file_id,
                        sha1: info.content_sha1,
                        bytes: info.content_length,
                    })
                }
                TransferOp::DownloadFile {
                    connection_id,
                    file_id,
                    file_name: _,
                } => {
                    let session = executor.session(connection_id)?;
                    let downloaded = session
                        .download_file_by_id(&file_id)
                        .await
                        .map_err(ConnectionError::from)?;
                    Ok(OpReceipt::Downloaded {
                        sha1: downloaded.content_sha1,
                        payload: Arc::new(downloaded.bytes),
                    })
                }
                TransferOp::StartLargeFile {
                    connection_id,
                    bucket_id,
                    file_name,
                    content_type,
                } => {
                    let session = executor.session(connection_id)?;
                    let info = session
                        .start_large_file(&bucket_id, &file_name, &content_type, None)
                        .await
                        .map_err(ConnectionError::from)?;
                    Ok(OpReceipt::LargeFileStarted {
                        file_id: info.file_id,
                    })
                }
                TransferOp::UploadPart {
                    connection_id,
                    file_id,
                    part_number,
                    payload,
                } => {
                    let session = executor.session(connection_id)?;
                    // Part URL per attempt, per the T008 law: part URLs are
                    // third-host calls — never reauthed, never rate-retried;
                    // the answer to a failed part call is re-ACQUIRING the
                    // part URL. Fresh URL per op is the simplest correct
                    // realization (one URL is reusable for all parts of one
                    // file — caching that in the executor is slice-4 polish).
                    let part = session
                        .get_upload_part_url(&file_id)
                        .await
                        .map_err(ConnectionError::from)?;
                    // Part-local progress folds reach the display layer
                    // through the engine's reporter: the callback receives
                    // the PART-LOCAL byte count as chunks are handed to the
                    // socket. The engine folds it onto the absorbed base and
                    // publishes it — display-only, never the ledger.
                    let on_chunk: Option<Arc<dyn Fn(u64) + Send + Sync>> =
                        Some(Arc::new(move |part_local: u64| progress.report(part_local)));
                    let receipt = session
                        .upload_part_streaming(
                            &part.upload_url,
                            &part.authorization_token,
                            part_number,
                            payload.as_slice(),
                            UPLOAD_PART_STREAM_CHUNK,
                            on_chunk,
                        )
                        .await
                        .map_err(ConnectionError::from)?;
                    Ok(OpReceipt::PartUploaded {
                        part_number: receipt.part_number,
                        sha1: receipt.content_sha1,
                        bytes: receipt.content_length,
                    })
                }
                TransferOp::FinishLargeFile {
                    connection_id,
                    file_id,
                    part_sha1s,
                } => {
                    let session = executor.session(connection_id)?;
                    let info = session
                        .finish_large_file(&file_id, &part_sha1s)
                        .await
                        .map_err(ConnectionError::from)?;
                    Ok(OpReceipt::LargeFileFinished {
                        file_id: info.file_id,
                        total_bytes: info.content_length,
                    })
                }
                TransferOp::CancelUpload {
                    connection_id,
                    file_id,
                } => {
                    // b2_cancel_large_file (v4: file_id only — live-verified
                    // during T008). Issued by the engine's cancel cleanup for
                    // half-built multipart transfers.
                    let session = executor.session(connection_id)?;
                    session
                        .cancel_large_file(&file_id)
                        .await
                        .map_err(ConnectionError::from)?;
                    Ok(OpReceipt::Cancelled { acknowledged: true })
                }
                TransferOp::CopyFile {
                    connection_id,
                    source_file_id,
                    dest_file_name,
                } => {
                    let session = executor.session(connection_id)?;
                    let info = session
                        .copy_file(&source_file_id, &dest_file_name)
                        .await
                        .map_err(ConnectionError::from)?;
                    // "none" receipts (parts-assembled sources) decode as
                    // None — the engine verifies when comparable ("none" law).
                    let sha1 = (info.content_sha1 != "none").then(|| info.content_sha1.clone());
                    Ok(OpReceipt::Copied {
                        file_id: info.file_id,
                        sha1,
                        bytes: info.content_length,
                    })
                }
                TransferOp::CopyPart {
                    connection_id,
                    source_file_id,
                    large_file_id,
                    part_number,
                    source_offset,
                    source_len,
                } => {
                    let session = executor.session(connection_id)?;
                    // Server-side part copy — no bytes flow, no digest is
                    // prepared (the "verify when comparable, never invent"
                    // law: the engine never held these bytes to verify
                    // against). The receipt is the same shape as an
                    // uploaded part's.
                    let part = session
                        .copy_part(
                            &source_file_id,
                            &large_file_id,
                            part_number,
                            source_offset,
                            source_len,
                        )
                        .await
                        .map_err(ConnectionError::from)?;
                    Ok(OpReceipt::PartUploaded {
                        part_number: part.part_number,
                        sha1: part.content_sha1,
                        bytes: part.content_length,
                    })
                }
                TransferOp::DeleteFile {
                    connection_id,
                    file_id,
                    file_name,
                } => {
                    // The receipt ({fileId, fileName}) echoes what went —
                    // nothing to verify; a missing source version is the
                    // server's own 400→error path, surfaced by the engine.
                    let session = executor.session(connection_id)?;
                    let del = session
                        .delete_file_version(&file_id, &file_name)
                        .await
                        .map_err(ConnectionError::from)?;
                    debug_assert_eq!(del.file_id, file_id);
                    Ok(OpReceipt::Deleted {
                        file_id: del.file_id,
                    })
                }
                TransferOp::ListUnfinishedFiles {
                    connection_id,
                    bucket_id,
                } => {
                    // T011 slice 2 reconcile input: every unfinished large
                    // file of the bucket, every page, through the freshly
                    // attached session. Only the reconcile needs the rows.
                    let session = executor.session(connection_id)?;
                    let files = session
                        .list_unfinished_files_all(&bucket_id)
                        .await
                        .map_err(ConnectionError::from)?
                        .into_iter()
                        .map(|f| UnfinishedFile {
                            file_id: f.file_id,
                            file_name: f.file_name,
                            upload_timestamp: f.upload_timestamp,
                        })
                        .collect();
                    Ok(OpReceipt::UnfinishedListed { files })
                }
            }
        })
    }
}

/// Small-op helper: `b2_upload_file` takes the payload by value
/// (`Vec<u8>`), so the shared bytes are cloned out at the last moment. The
/// part path does NOT clone — `b2_upload_part` streams slices of ONE
/// `Bytes` copy (`UPLOAD_PART_STREAM_CHUNK`), so a multipart payload stays
/// shared all the way to the wire.
fn b2_bytes(payload: Arc<Vec<u8>>) -> Vec<u8> {
    Arc::try_unwrap(payload).unwrap_or_else(|shared| shared.as_ref().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Registry law: ops resolve only REGISTERED ids; unregister detaches
    /// without touching in-flight snapshots (a fresh session clone).
    #[test]
    fn register_unregister_resolve() {
        let conns = Connections::new();
        assert!(conns.is_empty());

        let key_id = "test-key";
        let session = Arc::new(B2Session::from_auth(
            key_id,
            "test-key-app",
            // Minimal auth shell — never used (no wire calls in this test);
            // resolution alone is the subject.
            crate::test_support::auth_shell(),
        ));
        conns.register(7, Arc::clone(&session));
        assert_eq!(conns.len(), 1);
        let resolved = conns.session(7).expect("registered id resolves");
        assert!(Arc::ptr_eq(&session, &resolved), "same Arc handed out");

        conns.unregister(7);
        assert!(conns.session(7).is_none(), "unregistered id is unknown");
        assert!(conns.is_empty());
    }
}
