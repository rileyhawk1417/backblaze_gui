//! T018 tier 3 — the deep-search **service**: one worker thread per walk,
//! a per-job cancel flag, per-page progress events, and the T014 commit at
//! completion only.
//!
//! Why NOT the transfer engine: the engine's contract is durable byte
//! transfer (hostable standalone, resumable after process death — D2). A
//! deep walk is read-only and trivially re-runnable; its only side effect
//! is the cache refresh, and a killed walk leaves the cache exactly as it
//! was. Forcing it into the engine would strain durable-resume invariants
//! for no honest gain, so it rides a small dedicated service here instead.
//! (Deviation from the plan's "engine job" wording — recorded in the task
//! file.)
//!
//! Laws:
//! - **Commit on completion only.** A completed walk (even a
//!   cap-truncated one — declared) replaces the bucket's cache rows and
//!   moves the freshness stamp. A cancelled or failed walk commits nothing
//!   — partial listings never claim freshness.
//! - **Progress is per page, honest counting.** `Progress(pages, objects,
//!   new_hits)` events flow through an unbounded channel — one per remote
//!   page, small, never a fake percentage (the walk cannot know the
//!   bucket's total ahead of time, so nothing pretends to be one).
//! - **One walk per bucket.** A second `start` for a running bucket is
//!   refused (`BucketBusy`); finished jobs are garbage-collected on the
//!   next successful start.
//! - The fetcher closure owns ALL networking (session clone via
//!   `Connection::deep_fetcher` in the bridge) — this module is
//!   offline-testable with fake page closures, exactly like the T014 walk
//!   layer.

use crate::browse::{
    BrowseError, DEEP_SEARCH_HIT_CAP, DeepWalkLimits, DeepWalkReport, MAX_DEEP_WALK_PAGES,
};
use crate::db::shared_db;
use crate::search::SearchHit;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, LazyLock, Mutex};

/// The blocking page-fetch seam (`Option<String>` = start name, `None` =
/// bucket root). Supplies networking, retry, and re-auth — this module
/// walks whichever pages it is handed.
pub type Fetcher =
    Box<dyn FnMut(Option<String>) -> Result<crate::browse::WalkPage, BrowseError> + Send>;

/// Per-page progress: cumulative counters plus ONLY this page's new hits.
#[derive(Clone, Debug, PartialEq)]
pub struct DeepSearchProgress {
    pub pages_walked: u32,
    pub objects_seen: u64,
    pub new_hits: Vec<SearchHit>,
}

/// The event stream of one job, in order. Exactly one terminal event
/// (`Done` or `Failed`) closes the stream from the producer side. The job's
/// terminal STATE is written BEFORE the terminal event is sent — a consumer
/// that received `Done` never reads a stale `Running`.
#[derive(Clone, Debug, PartialEq)]
pub enum DeepSearchEvent {
    Progress(DeepSearchProgress),
    Done {
        /// `true` = the walk finished (complete or cap-declared-truncated);
        /// `false` = the operator cancelled it — partial, cache untouched.
        completed: bool,
        pages_walked: u32,
        objects_seen: u64,
        hits_truncated: bool,
        /// The walker hit `MAX_DEEP_WALK_PAGES`: everything seen is real
        /// and the cache committed (a completed walk), but the bucket has
        /// keys past the ceiling — declared, never silent (tier law).
        page_capped: bool,
    },
    Failed {
        message: String,
    },
}

/// Late/second-query view of a job's terminal state. `Running` while the
/// terminal slot is unset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeepSearchState {
    Running,
    Complete,
    Cancelled,
    Failed,
}

#[derive(Debug, PartialEq)]
pub enum DeepSearchError {
    /// A walk is already running for this bucket.
    BucketBusy,
    /// No such job (never started, or garbage-collected).
    UnknownJob,
    /// The job's event receiver was already taken.
    AlreadySubscribed,
}

impl std::fmt::Display for DeepSearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeepSearchError::BucketBusy => {
                write!(f, "a deep search is already running for this bucket")
            }
            DeepSearchError::UnknownJob => write!(f, "no such deep search"),
            DeepSearchError::AlreadySubscribed => write!(f, "deep search already streaming"),
        }
    }
}

struct DeepJob {
    bucket_id: String,
    cancel: Arc<AtomicBool>,
    events: Option<mpsc::Receiver<DeepSearchEvent>>,
    terminal: Arc<Mutex<Option<DeepSearchState>>>,
}

static JOBS: LazyLock<Mutex<HashMap<u64, DeepJob>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT_JOB_ID: AtomicU64 = AtomicU64::new(1);

/// Start one walk. Returns the job id immediately; events flow through
/// [`take_events`], the terminal state through [`state_of`].
pub fn start(
    bucket_id: String,
    bucket_name: String,
    query: String,
    fetch_page: Fetcher,
) -> Result<u64, DeepSearchError> {
    let mut jobs = JOBS.lock().expect("deep-search registry poisoned");
    if jobs.values().any(|j| {
        j.bucket_id == bucket_id && j.terminal.lock().expect("terminal poisoned").is_none()
    }) {
        return Err(DeepSearchError::BucketBusy);
    }
    // Garbage-collect: keep running jobs, and finished jobs whose event
    // channel is still untaken (a late-attaching UI can still read them).
    jobs.retain(|_, j| {
        j.terminal.lock().expect("terminal poisoned").is_none() || j.events.is_some()
    });

    let job_id = NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed);
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<DeepSearchEvent>();
    let terminal = Arc::new(Mutex::new(None));
    jobs.insert(
        job_id,
        DeepJob {
            bucket_id: bucket_id.clone(),
            cancel: Arc::clone(&cancel),
            events: Some(rx),
            terminal: Arc::clone(&terminal),
        },
    );
    drop(jobs);

    std::thread::Builder::new()
        .name(format!("deep-search-{job_id}"))
        .spawn(move || {
            run(
                bucket_id,
                bucket_name,
                query,
                fetch_page,
                &tx,
                &cancel,
                &terminal,
            )
        })
        .expect("deep-search worker thread must spawn (OOM only)");
    Ok(job_id)
}

fn run(
    bucket_id: String,
    bucket_name: String,
    query: String,
    fetch_page: Fetcher,
    tx: &mpsc::Sender<DeepSearchEvent>,
    cancel: &AtomicBool,
    terminal: &Mutex<Option<DeepSearchState>>,
) {
    let limits = DeepWalkLimits {
        max_pages: MAX_DEEP_WALK_PAGES,
        hit_cap: DEEP_SEARCH_HIT_CAP,
    };
    let result = crate::browse::walk_deep(
        &query,
        limits,
        fetch_page,
        |event| {
            let _ = tx.send(DeepSearchEvent::Progress(DeepSearchProgress {
                pages_walked: event.pages_walked,
                objects_seen: event.objects_seen,
                new_hits: event.page_hits,
            }));
        },
        cancel,
    );
    let state = match result {
        Ok(report) => {
            let completed = !report.cancelled;
            if completed {
                commit_report(&report, &bucket_id, &bucket_name);
            }
            // Terminal state first, THEN the terminal event: receiving
            // `Done` guarantees `state_of` already speaks the truth.
            let state = if completed {
                DeepSearchState::Complete
            } else {
                DeepSearchState::Cancelled
            };
            *terminal.lock().expect("terminal poisoned") = Some(state.clone());
            let _ = tx.send(DeepSearchEvent::Done {
                completed,
                pages_walked: report.pages_walked,
                objects_seen: report.objects_seen,
                hits_truncated: report.hits_truncated,
                page_capped: report.truncated,
            });
            state
        }
        Err(err) => {
            *terminal.lock().expect("terminal poisoned") = Some(DeepSearchState::Failed);
            let _ = tx.send(DeepSearchEvent::Failed {
                message: err.to_string(),
            });
            DeepSearchState::Failed
        }
    };
    debug_assert_eq!(state_of_terminal(terminal), state);
}

fn state_of_terminal(terminal: &Mutex<Option<DeepSearchState>>) -> DeepSearchState {
    terminal
        .lock()
        .expect("terminal poisoned")
        .clone()
        .unwrap_or(DeepSearchState::Running)
}

/// The completed walk's commit: the ordinary T014 law — delete + insert
/// under the root prefix + freshness stamp, one transaction. The stamping
/// inside `replace_objects_under_prefix` is UPDATE-only; a bucket whose
/// cache row does not exist yet (the bucket-list write normally seeds it)
/// is seeded here so a REAL complete full walk can never be read back as
/// "never listed" by tier 2.
fn commit_report(report: &DeepWalkReport, bucket_id: &str, bucket_name: &str) {
    let rows = crate::browse::rows_under(&report.collected);
    if let Err(err) = shared_db().with(|db| {
        db.replace_objects_under_prefix(bucket_id, "", &rows)?;
        db.stamp_now_if_missing(bucket_id, Some(bucket_name))
    }) {
        // Best-effort by the DbHistory law: the walk itself already spoke
        // its truth (counts + terminal); a broken db must not wedge the
        // worker thread. Tier 2's own stamp semantics keep the story honest
        // (an old stamp still reads as old).
        eprintln!("deep_search commit failed: {err}");
    }
}

/// Take (once) the event receiver of one job. The bridge forwards it to a
/// `StreamSink`; a second subscribe fails with
/// [`DeepSearchError::AlreadySubscribed`].
pub fn take_events(job_id: u64) -> Result<mpsc::Receiver<DeepSearchEvent>, DeepSearchError> {
    let mut jobs = JOBS.lock().expect("deep-search registry poisoned");
    let job = jobs.get_mut(&job_id).ok_or(DeepSearchError::UnknownJob)?;
    job.events.take().ok_or(DeepSearchError::AlreadySubscribed)
}

/// The job's current state (`Running` while terminal is unset).
pub fn state_of(job_id: u64) -> Result<DeepSearchState, DeepSearchError> {
    let jobs = JOBS.lock().expect("deep-search registry poisoned");
    let job = jobs.get(&job_id).ok_or(DeepSearchError::UnknownJob)?;
    let terminal = job.terminal.lock().expect("terminal poisoned");
    Ok(terminal.clone().unwrap_or(DeepSearchState::Running))
}

/// Stop a walk between pages. `false` = unknown job. Cancelling a finished
/// job is a no-op on data (the walk already spoke its terminal truth).
pub fn cancel_walk(job_id: u64) -> bool {
    match JOBS
        .lock()
        .expect("deep-search registry poisoned")
        .get(&job_id)
    {
        Some(job) => {
            job.cancel.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod deep_search_tests {
    use super::*;
    use crate::browse::{WalkEntry, WalkPage};
    use crate::test_support::test_data_dir;
    use std::sync::atomic::AtomicUsize;

    const FIXED_OLD_STAMP: &str = "2026-12-01T00:00:00.000Z";

    /// Pages of (key, action) pairs; page N's continuation is the sentinel
    /// `next-N` pointing at page N+1 (empty when the pages are exhausted,
    /// or always when `pending_tail` stays true past the last page).
    /// Returns the closure plus a shared fetch-call counter.
    fn fake_pages(
        pages: Vec<Vec<(&'static str, Option<&'static str>)>>,
        pending_tail: bool,
    ) -> (Fetcher, Arc<AtomicUsize>) {
        let counter = Arc::new(AtomicUsize::new(0));
        let pages = Arc::new(pages);
        let c2 = Arc::clone(&counter);
        let closure: Fetcher = Box::new(move |start| {
            c2.fetch_add(1, Ordering::Relaxed);
            let idx = match start {
                None => 0,
                Some(s) => s
                    .strip_prefix("next-")
                    .and_then(|t| t.parse::<usize>().ok())
                    .expect("fake start sentinel shape"),
            };
            if idx >= pages.len() {
                return Err(BrowseError::Listing {
                    status: None,
                    code: String::new(),
                    message: "fake fetcher overran".to_owned(),
                });
            }
            Ok(WalkPage {
                entries: pages[idx]
                    .iter()
                    .map(|(key, action)| WalkEntry {
                        key: (*key).to_owned(),
                        file_id: format!("fid-{key}"),
                        content_length: (*key).len() as u64,
                        content_sha1: format!("sha-{key}"),
                        content_type: "text/plain".to_owned(),
                        upload_timestamp: 1_797_000_000,
                        action: (*action).map(|a| a.to_owned()),
                    })
                    .collect(),
                next_file_name: if idx + 1 < pages.len() || (pending_tail && idx + 1 == pages.len())
                {
                    Some(format!("next-{}", idx + 1))
                } else {
                    None
                },
            })
        });
        (closure, counter)
    }

    /// A one-page fetcher whose FIRST call parks on `release` (the test
    /// controls exactly when the walk proceeds), then returns a one-entry
    /// page that still PROMISES a continuation — the walk stops at the next
    /// loop-top (cancelled) rather than by exhausting pages, and a walk that
    /// walks past the barrier trips the test.
    fn barrier_pages(release: mpsc::Receiver<()>) -> Fetcher {
        Box::new(move |start| {
            debug_assert!(start.is_none(), "barrier fetcher only serves the root page");
            release.recv().expect("release channel");
            Ok(WalkPage {
                entries: vec![WalkEntry {
                    key: "z-only.txt".to_owned(),
                    file_id: "fid-z-only".to_owned(),
                    content_length: 10,
                    content_sha1: "sha-z-only".to_owned(),
                    content_type: "text/plain".to_owned(),
                    upload_timestamp: 1_797_000_000,
                    action: None,
                }],
                next_file_name: Some("next-1".to_owned()),
            })
        })
    }

    fn hit(key: &str) -> SearchHit {
        SearchHit {
            key: key.to_owned(),
            display_name: crate::db::display_name_of(key),
            file_id: format!("fid-{key}"),
            content_length: key.len() as u64,
            content_type: "text/plain".to_owned(),
            upload_timestamp: 1_797_000_000,
        }
    }

    fn drain(rx: mpsc::Receiver<DeepSearchEvent>) -> Vec<DeepSearchEvent> {
        rx.into_iter().collect()
    }

    fn clear_deep_test_rows(bucket_id: &str) {
        shared_db()
            .with(|db| -> Result<(), String> {
                let conn = db.conn().map_err(|e| e.to_string())?;
                conn.execute("DELETE FROM object_cache WHERE bucket_id = ?1", [bucket_id])
                    .map_err(|e| e.to_string())?;
                conn.execute("DELETE FROM bucket_cache WHERE bucket_id = ?1", [bucket_id])
                    .map_err(|e| e.to_string())?;
                Ok(())
            })
            .expect("shared db reachable for deep-search tests");
    }

    /// Seed one cached row (via the ordinary commit path — its stamp write
    /// is then overwritten by `backdate_last_listed`, so tests control the
    /// stamp exactly and can detect whether a walk moved it at all).
    fn seed_ghost_row(bucket_id: &str) {
        shared_db()
            .with(|db| {
                db.replace_objects_under_prefix(
                    bucket_id,
                    "",
                    &[crate::db::ObjectCacheRow {
                        original_key: "ghost.txt".to_owned(),
                        file_id: "fid-ghost".to_owned(),
                        content_length: 12,
                        content_sha1: "sha-ghost".to_owned(),
                        content_type: "text/plain".to_owned(),
                        upload_timestamp: 1_797_000_000,
                    }],
                )
            })
            .expect("ghost row seeds");
        shared_db()
            .with(|db| db.backdate_last_listed(bucket_id, FIXED_OLD_STAMP))
            .expect("stamp backdated");
    }

    const GHOST: &str = "ghost.txt";

    #[test]
    fn stamp_now_if_missing_seeds_only_when_absent() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_stampseed";
        clear_deep_test_rows(bucket);
        shared_db()
            .with(|db| db.stamp_now_if_missing(bucket, Some("seeded-bucket")))
            .expect("seed stamps a rowless bucket");
        let (row_named, stamp1) = shared_db()
            .with(|db| {
                // ONE conn guard, BOTH columns — nested helper calls
                // (bucket_last_listed) while holding the conn mutex
                // self-deadlock the singleton.
                let conn = db.conn().map_err(|e| e.to_string())?;
                conn.query_row(
                    "SELECT bucket_name, last_listed FROM bucket_cache WHERE bucket_id = ?1",
                    [bucket],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
                )
                .map_err(|e| e.to_string())
            })
            .expect("read back");
        assert_eq!(row_named, "seeded-bucket", "the walker knows the name");
        assert!(stamp1.is_some(), "the seed carries a now-stamp");

        // An existing row must stay exactly as the replace wrote it (both
        // name and stamp): the UPDATE in the ordinary stamping path stays
        // the only mover for rowed buckets.
        std::thread::sleep(std::time::Duration::from_millis(3));
        shared_db()
            .with(|db| db.stamp_now_if_missing(bucket, Some("would-be-new-name")))
            .expect("no-op on existing row");
        let (name2, stamp2) = shared_db()
            .with(|db| {
                let conn = db.conn().map_err(|e| e.to_string())?;
                conn.query_row(
                    "SELECT bucket_name, last_listed FROM bucket_cache WHERE bucket_id = ?1",
                    [bucket],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
                )
                .map_err(|e| e.to_string())
            })
            .expect("read back 2");
        assert_eq!(name2, "seeded-bucket", "existing row's name untouched");
        assert_eq!(stamp1, stamp2, "existing row's stamp untouched");
    }

    #[test]
    fn complete_walk_streams_events_and_commits_the_cache() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_complete";
        clear_deep_test_rows(bucket);
        seed_ghost_row(bucket);
        let (fetcher, calls) = fake_pages(
            vec![
                vec![
                    ("docs/B.txt", None),
                    ("Hide.txt", Some("hide")),
                    ("z.txt", None),
                ],
                vec![("zzz/bear.txt", None)],
            ],
            false,
        );

        let job_id = start(
            bucket.to_owned(),
            "deep-complete".to_owned(),
            "b".to_owned(),
            fetcher,
        )
        .expect("start ok");
        let events = drain(take_events(job_id).expect("first subscribe ok"));

        // Pages in order; cumulative honest counters; page-sized hits; the
        // hide-marker row never counted.
        assert_eq!(
            events,
            vec![
                DeepSearchEvent::Progress(DeepSearchProgress {
                    pages_walked: 1,
                    objects_seen: 2,
                    new_hits: vec![hit("docs/B.txt")],
                }),
                DeepSearchEvent::Progress(DeepSearchProgress {
                    pages_walked: 2,
                    objects_seen: 3,
                    new_hits: vec![hit("zzz/bear.txt")],
                }),
                DeepSearchEvent::Done {
                    completed: true,
                    pages_walked: 2,
                    objects_seen: 3,
                    hits_truncated: false,
                    page_capped: false,
                },
            ],
            "two pages, hide-markers excluded, per-page hit slices"
        );
        assert_eq!(calls.load(Ordering::Relaxed), 2, "two remote pages");
        assert_eq!(state_of(job_id), Ok(DeepSearchState::Complete));

        // The commit swept the ghost, stored the walked rows, and moved the
        // stamp — tier 2 now answers over the FULL walked key space.
        let (rows, stamp) = shared_db()
            .with(|db| {
                let rows = db.list_objects(bucket).expect("rows read");
                let stamp = db.bucket_last_listed(bucket).expect("stamp read");
                Ok::<_, String>((rows, stamp))
            })
            .expect("shared db reachable");
        let keys: Vec<&str> = rows.iter().map(|r| r.original_key.as_str()).collect();
        assert_eq!(
            keys,
            vec!["docs/B.txt", "z.txt", "zzz/bear.txt"],
            "ghost swept, walked rows stored in key order"
        );
        assert_ne!(
            stamp.as_deref(),
            Some(FIXED_OLD_STAMP),
            "a complete walk moves the freshness stamp"
        );
    }

    #[test]
    fn cancelled_walk_commits_nothing_and_never_moves_the_stamp() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_cancel";
        clear_deep_test_rows(bucket);
        seed_ghost_row(bucket);

        let (release_tx, release_rx) = mpsc::channel::<()>();
        let job_id = start(
            bucket.to_owned(),
            "deep-cancel".to_owned(),
            "b".to_owned(),
            barrier_pages(release_rx),
        )
        .expect("start ok");
        let rx = take_events(job_id).expect("subscribe");
        // The barrier's first page is fetched and parked — no Progress yet
        // (the event fires per COMPLETED page; a parked page is not done).
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(cancel_walk(job_id), "job exists");
        release_tx.send(()).expect("release the barrier");

        // The released page completes (cancel is checked BETWEEN pages), the
        // next loop-top check stops the walk: one page walked, terminal =
        // Done{completed:false}, state Cancelled.
        let events = vec![
            rx.recv().expect("progress of the already-fetched page"),
            rx.recv().expect("terminal Done"),
        ];
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(
            events,
            vec![
                DeepSearchEvent::Progress(DeepSearchProgress {
                    pages_walked: 1,
                    objects_seen: 1,
                    new_hits: vec![],
                }),
                DeepSearchEvent::Done {
                    completed: false,
                    pages_walked: 1,
                    objects_seen: 1,
                    hits_truncated: false,
                    page_capped: false,
                },
            ],
            "barrier page lands once, then the cancel stops the walk"
        );
        assert_eq!(state_of(job_id), Ok(DeepSearchState::Cancelled));

        let (rows, stamp) = shared_db()
            .with(|db| {
                let rows = db.list_objects(bucket).expect("rows read");
                let stamp = db.bucket_last_listed(bucket).expect("stamp read");
                Ok::<_, String>((rows, stamp))
            })
            .expect("shared db reachable");
        assert_eq!(
            rows.iter()
                .map(|r| r.original_key.as_str())
                .collect::<Vec<_>>(),
            vec![GHOST],
            "cancelled walk commits nothing — the cache is untouched"
        );
        assert_eq!(
            stamp.as_deref(),
            Some(FIXED_OLD_STAMP),
            "a cancelled walk never claims freshness"
        );
    }

    #[test]
    fn second_start_while_running_is_busy_then_the_next_walk_runs() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_busy";
        clear_deep_test_rows(bucket);

        let (release_tx, release_rx) = mpsc::channel::<()>();
        let job1 = start(
            bucket.to_owned(),
            "deep-busy".to_owned(),
            "x".to_owned(),
            barrier_pages(release_rx),
        )
        .expect("first walk runs");
        let _rx1 = take_events(job1).expect("subscribe job1");
        std::thread::sleep(std::time::Duration::from_millis(30));

        let busy = start(
            bucket.to_owned(),
            "deep-busy".to_owned(),
            "x".to_owned(),
            fake_pages(vec![vec![("a.txt", None)]], false).0,
        );
        assert_eq!(busy, Err(DeepSearchError::BucketBusy));

        // Unwind the first walk: cancel first, then release — the barrier
        // page lands, the between-page check stops the walk (Cancelled).
        // Once it is terminal the bucket is free again — and the
        // garbage-collection dropped the consumed job1.
        cancel_walk(job1);
        release_tx.send(()).expect("release job1");
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(state_of(job1), Ok(DeepSearchState::Cancelled));

        let (fetcher3, calls3) = fake_pages(vec![vec![("after.txt", None)]], false);
        let job3 = start(
            bucket.to_owned(),
            "deep-busy".to_owned(),
            "x".to_owned(),
            fetcher3,
        )
        .expect("bucket busy-gates only RUNNING walks");
        let events3 = drain(take_events(job3).expect("subscribe job3"));
        assert!(matches!(
            &events3[..],
            [
                _,
                DeepSearchEvent::Done {
                    completed: true,
                    ..
                }
            ]
        ));
        assert_eq!(calls3.load(Ordering::Relaxed), 1, "single page walked");
    }

    #[test]
    fn take_events_is_one_shot_and_unknown_jobs_fail() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_oneshot";
        clear_deep_test_rows(bucket);
        assert!(
            matches!(take_events(999_999), Err(DeepSearchError::UnknownJob)),
            "unknown job"
        );
        assert_eq!(
            state_of(999_999),
            Err(DeepSearchError::UnknownJob),
            "state query is also unknown-job honest"
        );

        let (fetcher, _calls) = fake_pages(vec![vec![("only.txt", None)]], false);
        let job_id = start(
            bucket.to_owned(),
            "deep-oneshot".to_owned(),
            "x".to_owned(),
            fetcher,
        )
        .expect("start ok");
        let _rx = take_events(job_id).expect("first take ok");
        drain(_rx);
        assert!(
            matches!(take_events(job_id), Err(DeepSearchError::AlreadySubscribed)),
            "a second subscribe cannot silently steal or replay events"
        );
    }

    #[test]
    fn failed_walk_commits_nothing_and_reports_the_error() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_failed";
        clear_deep_test_rows(bucket);
        seed_ghost_row(bucket);
        // One real page, then the tail keeps promising a next page the fake
        // cannot serve — the walk's own over-run error surfaces as Failed.
        let (fetcher, calls) = fake_pages(vec![vec![("ok.txt", None)]], true);

        let job_id = start(
            bucket.to_owned(),
            "deep-failed".to_owned(),
            "x".to_owned(),
            fetcher,
        )
        .expect("start ok");
        let events = drain(take_events(job_id).expect("subscribe"));

        assert!(matches!(
            &events[..2],
            [DeepSearchEvent::Progress(_), DeepSearchEvent::Failed { .. }]
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 2, "page + failed tail");
        assert_eq!(state_of(job_id), Ok(DeepSearchState::Failed));

        let (rows, stamp) = shared_db()
            .with(|db| {
                let rows = db.list_objects(bucket).expect("rows read");
                let stamp = db.bucket_last_listed(bucket).expect("stamp read");
                Ok::<_, String>((rows, stamp))
            })
            .expect("shared db reachable");
        assert_eq!(
            rows.iter()
                .map(|r| r.original_key.as_str())
                .collect::<Vec<_>>(),
            vec![GHOST],
            "a failed walk commits nothing"
        );
        assert_eq!(
            stamp.as_deref(),
            Some(FIXED_OLD_STAMP),
            "a failed walk never claims freshness"
        );
    }

    // --- Emulated >5k proof. The task file's done-condition ("tier 3 deep
    // search over a >5k-object bucket completes with live progress and
    // cancel works") is carried by these synthetic buckets instead of a
    // live API pull (user call 2026-12-09: listings burn Class C
    // transactions and invite 429s for nothing the Fetcher seam cannot
    // fake). The service path is the REAL one — `run()` rides the
    // production MAX_DEEP_WALK_PAGES / DEEP_SEARCH_HIT_CAP — so every cap
    // crossed below is the exact number the UI will be told about.

    /// A synthetic bucket of `pages × per_page` objects. Every
    /// `hits_every`-th absolute index produces key `bulk/{abs:06}-hit.txt`
    /// (the "hit" query matches exactly the multiples — counts exact by
    /// construction), the rest `bulk/{abs:06}-plain.txt`. `park` holds the
    /// one named page inside its fetch until released; every earlier
    /// page's event has already flowed by then, so a test can cancel while
    /// the walk sits mid-bucket. Pages past `pages` error loudly (a
    /// runaway walk cannot sneak past the fake).
    fn bulk_fetcher(
        pages: usize,
        per_page: usize,
        hits_every: usize,
        park: Option<(usize, mpsc::Receiver<()>)>,
    ) -> (Fetcher, Arc<AtomicUsize>) {
        let counter = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::clone(&counter);
        let closure: Fetcher = Box::new(move |start| {
            c2.fetch_add(1, Ordering::Relaxed);
            let idx = match start {
                None => 0usize,
                Some(s) => s
                    .strip_prefix("next-")
                    .and_then(|t| t.parse::<usize>().ok())
                    .expect("fake start sentinel shape"),
            };
            if idx >= pages {
                return Err(BrowseError::Listing {
                    status: None,
                    code: String::new(),
                    message: "fake bulk fetcher overran".to_owned(),
                });
            }
            if let Some((parked, release)) = &park
                && idx == *parked
            {
                release.recv().expect("release the parked bulk page");
            }
            let entries = (0..per_page)
                .map(|i| {
                    let abs = idx * per_page + i;
                    let hit = hits_every > 0 && abs.is_multiple_of(hits_every);
                    WalkEntry {
                        key: if hit {
                            format!("bulk/{abs:06}-hit.txt")
                        } else {
                            format!("bulk/{abs:06}-plain.txt")
                        },
                        file_id: format!("fid-{idx}-{i}"),
                        content_length: 12,
                        content_sha1: "sha-bulk".to_owned(),
                        content_type: "text/plain".to_owned(),
                        upload_timestamp: 1_797_000_000,
                        action: None,
                    }
                })
                .collect();
            Ok(WalkPage {
                entries,
                next_file_name: (idx + 1 < pages).then(|| format!("next-{}", idx + 1)),
            })
        });
        (closure, counter)
    }

    #[test]
    fn emulated_6k_bucket_completes_with_honest_progress_and_commits() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_bulk_complete";
        clear_deep_test_rows(bucket);
        seed_ghost_row(bucket);
        // 6_000 objects — past the >5k bar, one PAGE_SIZE-scale page
        // (1_000) per fetch, 120 hits by construction.
        let (fetcher, calls) = bulk_fetcher(6, 1000, 50, None);

        let job_id = start(
            bucket.to_owned(),
            "deep-bulk-complete".to_owned(),
            "hit".to_owned(),
            fetcher,
        )
        .expect("start ok");
        let events = drain(take_events(job_id).expect("subscribe"));

        assert_eq!(events.len(), 7, "six page ticks + one terminal");
        for (nth, event) in events[..6].iter().enumerate() {
            let p = match event {
                DeepSearchEvent::Progress(p) => p,
                _ => panic!("no early terminal — page tick {nth} first"),
            };
            assert_eq!(p.pages_walked as usize, nth + 1);
            assert_eq!(p.objects_seen as usize, (nth + 1) * 1000);
            assert_eq!(p.new_hits.len(), 20, "1_000/50 exact page slice");
        }
        assert!(matches!(
            events.last(),
            Some(DeepSearchEvent::Done {
                completed: true,
                pages_walked: 6,
                objects_seen: 6000,
                hits_truncated: false,
                page_capped: false,
            })
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 6, "one fetch per page");
        assert_eq!(state_of(job_id), Ok(DeepSearchState::Complete));

        // Completion commits: the ghost swept, every walked row stored, the
        // stamp moved — tier 2 now answers over the full 6_000-key space.
        let (rows, stamp) = shared_db()
            .with(|db| {
                let rows = db.list_objects(bucket).expect("rows read");
                let stamp = db.bucket_last_listed(bucket).expect("stamp read");
                Ok::<_, String>((rows, stamp))
            })
            .expect("shared db reachable");
        assert_eq!(rows.len(), 6000, "all walked rows committed");
        assert!(
            !rows.iter().any(|r| r.original_key == GHOST),
            "the cache replace swept the ghost"
        );
        for probe in ["bulk/000000-hit.txt", "bulk/005950-hit.txt"] {
            assert!(
                rows.iter().any(|r| r.original_key == probe),
                "spot row {probe} present"
            );
        }
        assert_ne!(stamp.as_deref(), Some(FIXED_OLD_STAMP));
    }

    #[test]
    fn emulated_cancel_mid_6k_stream_stops_between_pages_and_decommits() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_bulk_cancel";
        clear_deep_test_rows(bucket);
        seed_ghost_row(bucket);
        // 8 pages of 1_000; the SEVENTH fetch parks before its page lands.
        // Cancel arrives while the worker sits mid-bucket (6_000 seen); the
        // parked page may still complete (between-pages law), then the next
        // loop top stops the walk — page 8 is never fetched (the overrun
        // error is the runaway tripwire).
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let (fetcher, calls) = bulk_fetcher(8, 1000, 1000, Some((6, release_rx)));

        let job_id = start(
            bucket.to_owned(),
            "deep-bulk-cancel".to_owned(),
            "hit".to_owned(),
            fetcher,
        )
        .expect("start ok");
        let rx = take_events(job_id).expect("subscribe");
        // Six page ticks are already in the buffer and the worker is parked
        // inside the seventh fetch — cancel now.
        for nth in 1..=6 {
            match rx.recv().expect("progress of pages 1..6") {
                DeepSearchEvent::Progress(p) => {
                    assert_eq!(p.pages_walked as usize, nth);
                    assert_eq!(p.objects_seen as usize, nth * 1000);
                }
                _ => panic!("no early terminal before the cancel"),
            }
        }
        assert!(cancel_walk(job_id), "job alive at cancel time");
        let _ = release_tx.send(());

        // The parked page may or may not have been reached (cancel between
        // pages is genuinely timing-shaped at the boundary): the tail is
        // either [Progress(7), Done] or just Done — both must be honest.
        let tail: Vec<DeepSearchEvent> = rx.into_iter().collect();
        let terminal = match tail.last() {
            Some(DeepSearchEvent::Done {
                completed: false,
                pages_walked,
                objects_seen,
                hits_truncated: false,
                page_capped: false,
            }) => (*pages_walked, *objects_seen),
            other => panic!("cancel must be the terminal truth, got {other:?}"),
        };
        let expected: (u32, u64) = if tail.len() == 2 {
            (7, 7000)
        } else {
            (6, 6000)
        };
        assert_eq!(terminal, expected, "cancel after 6_000 seen, at most 7_000");
        assert!(
            tail.len() == 1 || matches!(&tail[0], DeepSearchEvent::Progress(_)),
            "at most the in-flight page ticks between cancel and Done"
        );
        assert_eq!(
            calls.load(Ordering::Relaxed),
            terminal.0 as usize,
            "no fetch past the cancel — page 8 never fetched"
        );
        assert_eq!(state_of(job_id), Ok(DeepSearchState::Cancelled));

        // Cancelled commits NOTHING: the ghost row and old stamp stay.
        let (rows, stamp) = shared_db()
            .with(|db| {
                let rows = db.list_objects(bucket).expect("rows read");
                let stamp = db.bucket_last_listed(bucket).expect("stamp read");
                Ok::<_, String>((rows, stamp))
            })
            .expect("shared db reachable");
        assert_eq!(rows.len(), 1, "only the ghost remains");
        assert_eq!(rows[0].original_key, GHOST);
        assert_eq!(stamp.as_deref(), Some(FIXED_OLD_STAMP));
    }

    #[test]
    fn emulated_hits_cross_the_production_cap_and_are_declared() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_bulk_hitcap";
        clear_deep_test_rows(bucket);
        seed_ghost_row(bucket);
        // 3_000 objects, ALL of them match: the production DEEP_SEARCH_HIT_CAP
        // (2_000) is the ceiling the service actually runs.
        let (fetcher, calls) = bulk_fetcher(3, 1000, 1, None);

        let job_id = start(
            bucket.to_owned(),
            "deep-bulk-hitcap".to_owned(),
            "hit".to_owned(),
            fetcher,
        )
        .expect("start ok");
        let events = drain(take_events(job_id).expect("subscribe"));

        assert_eq!(events.len(), 4);
        let mut streamed_hits = 0u32;
        for (nth, event) in events[..3].iter().enumerate() {
            let p = match event {
                DeepSearchEvent::Progress(p) => p,
                _ => panic!("progress first at page {nth}"),
            };
            assert_eq!(p.pages_walked as usize, nth + 1);
            assert_eq!(p.objects_seen as usize, (nth + 1) * 1000);
            // Pages one and two stream 1_000 each; page three's matches
            // never stream — never silently: objects_seen still counts them
            // and the terminal declares hits_truncated.
            streamed_hits += p.new_hits.len() as u32;
        }
        assert_eq!(streamed_hits, DEEP_SEARCH_HIT_CAP);
        assert!(matches!(
            events.last(),
            Some(DeepSearchEvent::Done {
                completed: true,
                pages_walked: 3,
                objects_seen: 3000,
                hits_truncated: true,
                page_capped: false,
            })
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 3);
        assert_eq!(state_of(job_id), Ok(DeepSearchState::Complete));
        // Cap-truncated is still COMPLETED: the commit is the completion's,
        // the cap is declared at the terminal.
        let (rows, stamp) = shared_db()
            .with(|db| {
                let rows = db.list_objects(bucket).expect("rows read");
                Ok::<_, String>((rows, db.bucket_last_listed(bucket).expect("stamp read")))
            })
            .expect("shared db reachable");
        assert_eq!(rows.len(), 3000);
        assert_ne!(stamp.as_deref(), Some(FIXED_OLD_STAMP));
    }

    #[test]
    fn emulated_runaway_walk_declares_the_production_page_cap() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        test_data_dir();
        let bucket = "4_zz_deep_bulk_pagecap";
        clear_deep_test_rows(bucket);
        seed_ghost_row(bucket);
        // One page past the service's production MAX_DEEP_WALK_PAGES,
        // single-object pages (cheap): the walk stops AT the cap and the
        // terminal must carry the page-cap truth (page_capped) — the same
        // `truncated` honesty the walk report declares.
        let (fetcher, calls) = bulk_fetcher((MAX_DEEP_WALK_PAGES + 1) as usize, 1, 0, None);

        let job_id = start(
            bucket.to_owned(),
            "deep-bulk-pagecap".to_owned(),
            "hit".to_owned(),
            fetcher,
        )
        .expect("start ok");
        let events = drain(take_events(job_id).expect("subscribe"));

        assert_eq!(events.len(), MAX_DEEP_WALK_PAGES as usize + 1);
        for (nth, event) in events[..MAX_DEEP_WALK_PAGES as usize].iter().enumerate() {
            let p = match event {
                DeepSearchEvent::Progress(p) => p,
                _ => panic!("progress first at page {nth}"),
            };
            assert_eq!(p.pages_walked as usize, nth + 1);
            assert_eq!(p.objects_seen as usize, nth + 1);
            assert!(p.new_hits.is_empty(), "no 'hit' keys in this bucket");
        }
        match events.last() {
            Some(DeepSearchEvent::Done {
                completed: true,
                pages_walked,
                objects_seen,
                hits_truncated: false,
                page_capped: true,
            }) => {
                assert_eq!(*pages_walked, MAX_DEEP_WALK_PAGES);
                assert_eq!(*objects_seen, u64::from(MAX_DEEP_WALK_PAGES));
            }
            other => panic!("terminal must carry the page-cap truth, got {other:?}"),
        }
        assert_eq!(
            calls.load(Ordering::Relaxed),
            MAX_DEEP_WALK_PAGES as usize,
            "page MAX+1 never fetched"
        );
        assert_eq!(state_of(job_id), Ok(DeepSearchState::Complete));
        // A page-capped walk is completed: commit + fresh stamp, ceiling
        // declared in the terminal (s4 keeps an eye on what that stamp
        // claims about key space the walk did not finish).
        let (rows, stamp) = shared_db()
            .with(|db| {
                let rows = db.list_objects(bucket).expect("rows read");
                Ok::<_, String>((rows, db.bucket_last_listed(bucket).expect("stamp read")))
            })
            .expect("shared db reachable");
        assert_eq!(rows.len(), MAX_DEEP_WALK_PAGES as usize);
        assert_ne!(stamp.as_deref(), Some(FIXED_OLD_STAMP));
    }
}
