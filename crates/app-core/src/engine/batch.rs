//! Batch — directory fan-out registry (T015 slice, shell-only).
//!
//! A directory transfer is NOT a new job kind: every child stays a normal
//! engine job (six-state law, T011 durable checkpoints, pause/resume/cancel
//! per child untouched). The batch is the GROUPING: it registers the child
//! ids and derives an aggregate snapshot from them. Partial failure keeping
//! completed parts is structural — each child settles independently — and
//! "retry the batch" means "requeue the failed children" (a missing or
//! mutated source keeps failing loudly; nothing is re-planned behind the
//! user's back).
//!
//! The derivation is a pure function over child snapshots, so the whole
//! batch layer is unit-testable without an engine or a wire.

#[cfg(test)]
use super::job::JobKind;
use super::job::{JobId, JobSnapshot, JobState};
use crate::engine_surface::EngineFacadeError;

pub type BatchId = u64;

/// `b2_upload_file`'s magic content type: the server guesses from the file
/// extension (B2's documented behavior). Directory uploads arrive with
/// heterogeneous types; guessing beats a blanket application/octet-stream.
pub const AUTO_CONTENT_TYPE: &str = "b2/x-auto";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchKind {
    DirectoryUpload,
    DirectoryDownload,
    /// T016 server-side folder fan-out: one CopyMove child per cached row.
    DirectoryMove,
    /// T016 4b: the same fan-out with delete_source never set — the source
    /// folder is left untouched, destination names simply accumulate.
    DirectoryCopy,
}

impl std::fmt::Display for BatchKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BatchKind::DirectoryUpload => write!(f, "directory upload"),
            BatchKind::DirectoryDownload => write!(f, "directory download"),
            BatchKind::DirectoryMove => write!(f, "directory move"),
            BatchKind::DirectoryCopy => write!(f, "directory copy"),
        }
    }
}

impl BatchKind {
    /// Stable registry token. The Display text above is for humans; THIS is
    /// what the persisted batch table stores (T016 slice 3), so a reworded
    /// label can never orphan a row.
    pub fn key(&self) -> &'static str {
        match self {
            BatchKind::DirectoryUpload => "directory_upload",
            BatchKind::DirectoryDownload => "directory_download",
            BatchKind::DirectoryMove => "directory_move",
            BatchKind::DirectoryCopy => "directory_copy",
        }
    }

    /// Inverse of [`key`](Self::key); unknown tokens fail loud at boot.
    pub fn from_key(key: &str) -> Option<BatchKind> {
        match key {
            "directory_upload" => Some(BatchKind::DirectoryUpload),
            "directory_download" => Some(BatchKind::DirectoryDownload),
            "directory_move" => Some(BatchKind::DirectoryMove),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Batch {
    pub id: BatchId,
    pub kind: BatchKind,
    pub name: String,
    /// Child job ids, enqueue order (deterministic: the walk is sorted).
    pub children: Vec<JobId>,
    /// Upload: local source directory. Download: local destination
    /// directory. Display + future re-scan; nothing re-plans behind the
    /// user's back.
    pub root: String,
    /// Upload: remote key prefix (`""` = bucket root). Download: the remote
    /// prefix mirrored into `root`.
    pub key_prefix: String,
    /// T029 s4 — planned-download children the user skipped (rel path +
    /// size). They carry no job row; this list is their per-child truth. Empty
    /// for every other batch kind.
    pub skipped: Vec<SkippedChild>,
}

/// One skipped child of a planned directory download (T029 s4). Skips never
/// enqueue and never write — the batch record carries their identity so the
/// Transfers view can name exactly what was skipped and why it exists as a
/// decision rather than a missing row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedChild {
    /// Path relative to the destination, remote-key direction (the row's
    /// `rel_path` from the enqueue walk — the same path the dialog showed).
    pub rel_path: String,
    /// The remote file's content length (the size that would have landed).
    pub content_length: u64,
}

/// One file the directory walk produced (upload side).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirFile {
    /// Path relative to the walked root, remote-key direction (`a/b/c.txt`).
    pub rel_key: String,
    /// Absolute local path to read from.
    pub abs: std::path::PathBuf,
}

/// Walk a directory recursively into upload children. Files only, sorted
/// for determinism; symlinks are skipped (a cycle is a lie about size); a
/// permission error fails LOUD (silently skipping entries would pretend the
/// source is the truth — §6: never lie about what transferred).
pub fn walk_directory(root: &std::path::Path) -> Result<Vec<DirFile>, EngineFacadeError> {
    let mut out: Vec<DirFile> = Vec::new();
    let mut stack = vec![(std::path::PathBuf::from(root), String::new())];
    while let Some((dir, rel_root)) = stack.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| EngineFacadeError::Io {
            what: format!("{}: {e}", dir.display()),
        })?;
        for entry in entries {
            let entry = entry.map_err(|e| EngineFacadeError::Io {
                what: format!("{}: {e}", dir.display()),
            })?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if rel_root.is_empty() {
                name
            } else {
                format!("{rel_root}/{name}")
            };
            // One `symlink_metadata` resolves the entry WITHOUT following:
            // symlinks are skipped on purpose (a cycle must not loop, and a
            // linked file double-counts bytes).
            let meta = std::fs::symlink_metadata(&path).map_err(|e| EngineFacadeError::Io {
                what: format!("{}: {e}", path.display()),
            })?;
            if meta.is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push((path, rel));
            } else if meta.is_file() {
                out.push(DirFile {
                    rel_key: rel,
                    abs: path,
                });
            }
        }
    }
    out.sort_by(|a, b| a.rel_key.cmp(&b.rel_key));
    Ok(out)
}

/// Aggregate batch state, derived from the children (never stored — state
/// that could drift is not state).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchState {
    /// Every child is `Queued` (or paused-back-to-Queued): nothing claimed.
    Queued,
    /// At least one child running.
    Running,
    /// Nothing running, at least one paused (a user pause mid-batch).
    Paused,
    /// Every child settled `Done`: the transfer truly completed.
    Done,
    /// Nothing active, ≥1 failed, ≥1 done — a failed batch the user can
    /// `retry_failed` (the completed children are NOT re-sent).
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchSnapshot {
    pub id: BatchId,
    pub kind: BatchKind,
    pub name: String,
    pub state: BatchState,
    /// Child counts by settled state (running/queued/paused are the rest).
    pub children_total: usize,
    pub children_done: usize,
    pub children_failed: usize,
    /// Aggregated bytes across children (`bytes_total` may be < the true
    /// total until every child claims — small jobs reveal 0 until claim
    /// time; display honestly with the per-child rows, not as a promise).
    pub bytes_total: u64,
    pub bytes_done: u64,
    /// T029 s4 — the skipped children, verbatim from the batch record.
    pub skipped: Vec<SkippedChild>,
}

/// Derive the aggregate from child snapshots in the batch's child order.
/// Children missing from the map (a settled-and-purged job) count as done —
/// the ledger/history row is the truth they settled into.
pub fn derive_snapshot(
    batch: &Batch,
    child_states: impl Fn(JobId) -> Option<JobSnapshot>,
) -> BatchSnapshot {
    let mut snap = BatchSnapshot {
        id: batch.id,
        kind: batch.kind,
        name: batch.name.clone(),
        state: BatchState::Done,
        children_total: batch.children.len(),
        children_done: 0,
        children_failed: 0,
        bytes_total: 0,
        bytes_done: 0,
        skipped: batch.skipped.clone(),
    };
    let mut running = 0usize;
    let mut queued = 0usize;
    let mut paused = 0usize;
    for &child in &batch.children {
        match child_states(child) {
            None => {
                snap.children_done += 1; // settled into history (see doc)
            }
            Some(s) => {
                snap.bytes_total += s.bytes_total;
                snap.bytes_done += s.bytes_done;
                match s.state {
                    JobState::Done => snap.children_done += 1,
                    JobState::Failed => snap.children_failed += 1,
                    JobState::Running | JobState::Pausing | JobState::Cancelling => running += 1,
                    JobState::Queued => queued += 1,
                    JobState::Paused => paused += 1,
                }
            }
        }
    }
    snap.state = if running > 0 {
        BatchState::Running
    } else if snap.children_done == snap.children_total {
        BatchState::Done
    } else if paused > 0 {
        BatchState::Paused
    } else if queued > 0 {
        BatchState::Queued
    } else {
        BatchState::Failed
    };
    snap
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(children: &[JobId]) -> Batch {
        Batch {
            id: 7,
            kind: BatchKind::DirectoryUpload,
            name: "photos → b:photos/".to_owned(),
            children: children.to_vec(),
            root: "/tmp/src".to_owned(),
            key_prefix: "photos/".to_owned(),
            skipped: Vec::new(),
        }
    }

    fn snap(job: JobId, state: JobState) -> JobSnapshot {
        JobSnapshot {
            id: job,
            kind: JobKind::Upload,
            connection_id: 1,
            name: format!("f{job}"),
            state,
            outcome: None,
            bytes_total: 100,
            bytes_done: match state {
                JobState::Done => 100,
                JobState::Running => 40,
                _ => 0,
            },
            attempts: 1,
        }
    }

    fn derive(batch: &Batch, children: &[JobSnapshot]) -> BatchSnapshot {
        let map: std::collections::HashMap<JobId, JobSnapshot> =
            children.iter().map(|s| (s.id, s.clone())).collect();
        derive_snapshot(batch, move |id| map.get(&id).cloned())
    }

    #[test]
    fn state_derivation_follows_the_worst_case() {
        // All queued → Queued.
        let b = batch(&[1, 2]);
        assert_eq!(
            derive(&b, &[snap(1, JobState::Queued), snap(2, JobState::Queued)]).state,
            BatchState::Queued
        );
        // Any running → Running (even with queued + paused + failed children).
        assert_eq!(
            derive(
                &b,
                &[
                    snap(1, JobState::Running),
                    snap(2, JobState::Failed),
                    snap(3, JobState::Paused)
                ]
            )
            .state,
            BatchState::Running
        );
        // No running, a pause, a queued → Paused wins over Queued.
        assert_eq!(
            derive(&b, &[snap(1, JobState::Paused), snap(2, JobState::Queued)]).state,
            BatchState::Paused
        );
        // All done → Done.
        assert_eq!(
            derive(&b, &[snap(1, JobState::Done), snap(2, JobState::Done)]).state,
            BatchState::Done
        );
        // Settled mix, nothing active → Failed (retry keeps completed parts).
        assert_eq!(
            derive(&b, &[snap(1, JobState::Done), snap(2, JobState::Failed)]).state,
            BatchState::Failed
        );
    }

    #[test]
    fn missing_children_count_as_done() {
        let b = batch(&[1, 2]);
        // Child 1 settled into history and left the live map: batch shows
        // done — the ledger, not the live map, is the settled truth.
        let s = derive(&b, &[snap(2, JobState::Done)]);
        assert_eq!(s.state, BatchState::Done);
        assert_eq!(s.children_done, 2);
    }

    #[test]
    fn bytes_aggregate_uses_current_child_progress() {
        let b = batch(&[1, 2]);
        let s = derive(&b, &[snap(1, JobState::Done), snap(2, JobState::Running)]);
        assert_eq!(s.bytes_total, 200);
        assert_eq!(s.bytes_done, 140);
    }

    #[test]
    fn walk_directory_sorts_files_recursive_and_skips_symlinks() {
        let root = std::env::temp_dir().join(format!("b2ui-batch-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub/deep")).unwrap();
        std::fs::write(root.join("b.txt"), "b").unwrap();
        std::fs::write(root.join("sub/a.txt"), "a").unwrap();
        std::fs::write(root.join("sub/deep/c.bin"), "c").unwrap();
        // A symlink to a real file is skipped; a symlink cycle must not hang.
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("sub"), root.join("loop")).unwrap();
        let files = walk_directory(&root).unwrap();
        let keys: Vec<String> = files.iter().map(|f| f.rel_key.clone()).collect();
        assert_eq!(
            keys,
            ["b.txt", "sub/a.txt", "sub/deep/c.bin"],
            "sorted, recursive, symlink-free"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
