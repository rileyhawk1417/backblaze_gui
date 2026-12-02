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

use b2_client::session::B2Session;

use crate::ConnectionError;
use crate::engine::{
    ConnectionId, OpFuture, OpReceipt, ProgressReporter, TransferOp, TransferOpExecutor,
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
    fn execute(&self, op: TransferOp, _progress: ProgressReporter) -> OpFuture {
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
                TransferOp::CancelUpload { connection_id, .. } => {
                    // b2_cancel_large_file is the slice-3 wire call. Small
                    // uploads have no server-side cancel; the engine never
                    // issues this op for them (cancel-before-op is a
                    // checkpoint decision). Fail loud if it ever arrives.
                    let _ = executor.session(connection_id)?;
                    Err(ConnectionError::InvalidResponse {
                        what: "CancelUpload is not wired for small uploads (b2_cancel_large_file lands with slice-3 multipart)".into(),
                    })
                }
            }
        })
    }
}

/// The client takes the payload by value (`Vec<u8>`); clones out of the
/// shared bytes at the last moment. Zero-copy would need a client-side
/// `Bytes` body type — a b2-client change, not an engine one.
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
