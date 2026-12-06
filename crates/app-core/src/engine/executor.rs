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
    /// `b2_start_large_file` — opens an unfinished large file. The receipt's
    /// `file_id` keys every later part/finish/cancel op of this job.
    StartLargeFile {
        connection_id: ConnectionId,
        bucket_id: String,
        file_name: String,
        content_type: String,
    },
    /// `b2_upload_part` — one planned slice to the file's part URL. The
    /// payload is the slice bytes (engine prepped them from the source);
    /// the executor resolves a part URL itself (per-attempt acquire: no
    /// cached token can go stale — the T008 re-acquire law played safe).
    UploadPart {
        connection_id: ConnectionId,
        file_id: String,
        part_number: u32,
        payload: Arc<Vec<u8>>,
    },
    /// `b2_finish_large_file` — assemble the parts in upload order (the
    /// sha1 array is engine-assembled from absorbed part receipts).
    FinishLargeFile {
        connection_id: ConnectionId,
        file_id: String,
        part_sha1s: Vec<String>,
    },
    /// Multipart cancel — aborts an unfinished large file server-side;
    /// drop its parts. Issued by the engine's cancel/cleanup path only.
    CancelUpload {
        connection_id: ConnectionId,
        file_id: String,
    },
    /// `b2_copy_file` — server-side copy of ONE source version under a
    /// destination key (the rename/move primitive; T016 live law: copy into
    /// an existing name accumulates a version, never replaces).
    CopyFile {
        connection_id: ConnectionId,
        source_file_id: String,
        dest_file_name: String,
    },
    /// `b2_copy_part` (v4, T016 slice 2) — server-side copy of ONE source
    /// range into one part of a STARTED large file. No bytes cross the
    /// engine: the range is sent as the inclusive `bytes=<start>-<end>`
    /// wire form, and the receipt is the same shape as an uploaded part's
    /// (server echo — the engine verifies order/duplicates, never digests).
    CopyPart {
        connection_id: ConnectionId,
        /// The source VERSION's file id.
        source_file_id: String,
        /// The destination large file (from `b2_start_large_file`).
        large_file_id: String,
        part_number: u32,
        /// Half-open carve of the source: `[offset, offset + len)`.
        source_offset: u64,
        source_len: u64,
    },
    /// `b2_delete_file_version` — remove ONE version (the move's second
    /// leg after the copy landed; the copy receipt, not cache hope, gates
    /// the delete).
    DeleteFile {
        connection_id: ConnectionId,
        file_id: String,
        file_name: String,
    },
    /// `b2_list_unfinished_large_files` — every unfinished large file of
    /// one bucket, every page (T011 slice 2). Reconcile input only: the
    /// recovery sweep lists a bucket through a freshly attached session and
    /// matches the listing against recovered ledger work — orphans get a
    /// server-side cancel, ledger file ids the bucket no longer knows fail
    /// their jobs loud.
    ListUnfinishedFiles {
        connection_id: ConnectionId,
        bucket_id: String,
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
    /// The unfinished large file exists server-side; carry its id.
    LargeFileStarted {
        file_id: String,
    },
    /// One part landed. `sha1` is the server-acknowledged part digest —
    /// verified against the engine-digested slice (T004 law, per part).
    PartUploaded {
        part_number: u32,
        sha1: String,
        bytes: u64,
    },
    /// The large file is assembled. Large-file receipts carry no whole-file
    /// digest (`contentSha1 == "none"`); `total_bytes` is the only size the
    /// server echoes — the engine verifies it against the plan.
    LargeFileFinished {
        file_id: String,
        total_bytes: u64,
    },
    /// Copy receipt: the DESTINATION version's id, the copied digest (a
    /// REAL sha1 for uploaded sources; `none` for parts-assembled ones →
    /// modeled as None — the engine verifies when comparable), and the
    /// server-echoed length.
    Copied {
        file_id: String,
        sha1: Option<String>,
        bytes: u64,
    },
    /// Delete receipt — `{fileId, fileName}` (live 2026-12-06). The id
    /// comes along as of T017 slice 3: permanent-delete jobs delete MANY
    /// versions in one job, so the absorb needs to know WHICH staged
    /// target this receipt settles (out-of-order / stray ids fail loud).
    Deleted {
        /// The server-echoed deleted version id (`fileId`).
        file_id: String,
    },
    Cancelled {
        /// true when the server acknowledged the cancel; false = "nothing to
        /// cancel" (file already gone) — both settle the job as
        /// `Done(Cancelled)`.
        acknowledged: bool,
    },
    /// The bucket's unfinished listing (T011 slice 2). Not progress — the
    /// reconcile sweep consumes the rows.
    UnfinishedListed {
        files: Vec<UnfinishedFile>,
    },
}

/// One row of a bucket's unfinished large-file listing. Only what the
/// reconcile needs — the rest of the wire row (account, retention, …) stays
/// in the b2-client layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnfinishedFile {
    pub file_id: String,
    pub file_name: String,
    pub upload_timestamp: u64,
}

impl OpReceipt {
    /// Progress value for the completed op.
    pub fn bytes_done(&self) -> u64 {
        match self {
            OpReceipt::Uploaded { bytes, .. } => *bytes,
            OpReceipt::Downloaded { payload, .. } => payload.len() as u64,
            OpReceipt::PartUploaded { bytes, .. } => *bytes,
            OpReceipt::Copied { bytes, .. } => *bytes,
            OpReceipt::LargeFileStarted { .. }
            | OpReceipt::LargeFileFinished { .. }
            | OpReceipt::Deleted { .. }
            | OpReceipt::UnfinishedListed { .. }
            | OpReceipt::Cancelled { .. } => 0,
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
            OpReceipt::LargeFileStarted { file_id } => {
                write!(f, "started large file {file_id}")
            }
            OpReceipt::PartUploaded {
                part_number, bytes, ..
            } => {
                write!(f, "uploaded part {part_number} ({bytes} B)")
            }
            OpReceipt::LargeFileFinished {
                file_id,
                total_bytes,
            } => {
                write!(f, "finished large file {file_id} ({total_bytes} B)")
            }
            OpReceipt::Copied { file_id, bytes, .. } => {
                write!(f, "copied to {file_id} ({bytes} B)")
            }
            OpReceipt::Deleted { file_id } => {
                write!(f, "deleted version {file_id}")
            }
            OpReceipt::Cancelled { acknowledged } => {
                write!(f, "cancelled (acknowledged={acknowledged})")
            }
            OpReceipt::UnfinishedListed { files } => {
                write!(f, "listed {} unfinished file(s)", files.len())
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
