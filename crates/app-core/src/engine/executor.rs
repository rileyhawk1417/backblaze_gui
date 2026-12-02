//! Operation seam (T010 slice 1) — the engine↔client boundary.
//!
//! Law (D1): the engine NEVER imports `b2-client`. Everything wire-level
//! flows through [`TransferOpExecutor`]. The real executor (over
//! `B2Session`) arrives in slice 2; tests drive fake executors; the
//! headless example proves the engine property without any client at all.
//!
//! The trait is dyn-safe via hand-rolled boxed futures — no `async-trait`
//! dependency, keeping app-core dep-clean.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::ConnectionError;

use super::job::ConnectionId;

/// Type-erased executor future.
pub type OpFuture = Pin<Box<dyn Future<Output = Result<OpReceipt, ConnectionError>> + Send>>;

/// One wire-level operation the engine asks a transport to perform. Ops are
/// self-contained: the executor resolves credentials/sessions itself from
/// the [`ConnectionId`].
#[derive(Debug, Clone)]
pub enum TransferOp {
    UploadSmall {
        connection_id: ConnectionId,
        bucket_id: String,
        file_name: String,
        content_type: String,
        payload: Arc<Vec<u8>>,
    },
    DownloadFile {
        connection_id: ConnectionId,
        file_id: String,
        file_name: String,
    },
    /// Multipart cancel — op shape exists now, wired by slice 3.
    CancelUpload {
        connection_id: ConnectionId,
        file_id: String,
    },
}

/// What an op produced. `sha1` fields are the *server-acknowledged* digest
/// or the payload digest for downloads — the engine verifies them (T004
/// integrity law) rather than trusting the transport.
#[derive(Debug, Clone)]
pub enum OpReceipt {
    Uploaded {
        file_id: String,
        sha1: String,
        bytes: u64,
    },
    Downloaded {
        payload: Arc<Vec<u8>>,
        sha1: String,
    },
    Cancelled {
        /// true when the server acknowledged the cancel; false = "nothing to
        /// cancel" (file already gone) — both settle the job as
        /// `Done(Cancelled)`.
        acknowledged: bool,
    },
}

impl OpReceipt {
    /// Progress value for the completed op.
    pub fn bytes_done(&self) -> u64 {
        match self {
            OpReceipt::Uploaded { bytes, .. } => *bytes,
            OpReceipt::Downloaded { payload, .. } => payload.len() as u64,
            OpReceipt::Cancelled { .. } => 0,
        }
    }
}

impl std::fmt::Display for OpReceipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpReceipt::Uploaded { file_id, bytes, .. } => {
                write!(f, "uploaded {file_id} ({bytes} B)")
            }
            OpReceipt::Downloaded { payload, .. } => {
                write!(f, "downloaded ({} B)", payload.len())
            }
            OpReceipt::Cancelled { acknowledged } => {
                write!(f, "cancelled (acknowledged={acknowledged})")
            }
        }
    }
}

/// Progress surface handed to an executor. Fires at op-defined checkpoints
/// (part/chunk boundaries); the engine translates calls into `Progress`
/// events + snapshot updates.
#[derive(Clone)]
pub struct ProgressReporter {
    report: Arc<dyn Fn(u64) + Send + Sync>,
}

impl std::fmt::Debug for ProgressReporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProgressReporter(_)")
    }
}

impl ProgressReporter {
    pub fn new(report: Arc<dyn Fn(u64) + Send + Sync>) -> ProgressReporter {
        ProgressReporter { report }
    }

    /// Report cumulative progress in bytes for the job so far.
    pub fn report(&self, bytes_done: u64) {
        (self.report)(bytes_done)
    }
}

/// The engine↔client seam. Object-safe (boxed future) so the engine can sit
/// behind `Arc<dyn TransferOpExecutor>` if handle ergonomics ever demand it;
/// the default is generic-in-E anyway.
pub trait TransferOpExecutor: Send + Sync + 'static {
    fn execute(&self, op: TransferOp, progress: ProgressReporter) -> OpFuture;
}
