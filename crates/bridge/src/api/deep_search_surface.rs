//! T018 s3 — the deep-search **bridge surface**. Start/state/cancel over
//! [`ConnectionHandle`] plus the `take_events` → StreamSink forwarder that
//! carries one job's event channel to Dart. Mapping layer only: caps,
//! commit-on-completion, cancel-as-truth and the one-walk-per-bucket gate
//! live in `app_core::deep_search` (offline-tested there against fake
//! fetchers). The forwarder never blocks — it dies when the channel closes
//! (the walk sent its terminal) or the Dart receiver stops accepting — so
//! no T013-class wedge is possible on this path; the Dart side cancels its
//! subscription fire-and-forget in any case.

use app_core::deep_search::{self, DeepSearchError, DeepSearchEvent, DeepSearchState};
use app_core::search::SearchHit;

use crate::frb_generated::StreamSink;

use super::app_surface::{BridgeError, ConnectionHandle};
use super::browse_surface::SearchHitDto;

impl From<DeepSearchError> for BridgeError {
    fn from(e: DeepSearchError) -> Self {
        // All three variants are local pre-wire refusals; the Display text
        // is the UI contract sentence and must arrive verbatim.
        BridgeError::Local {
            message: e.to_string(),
        }
    }
}

/// Started-walk info: the job id that cancels / state / events hang off.
/// `u64` per the numbers law (Dart `BigInt`).
#[derive(Debug, Clone)]
pub struct DeepSearchStartInfoDto {
    pub job_id: u64,
}

/// One event of a deep walk, in order, mirroring [`DeepSearchEvent`].
/// Exactly one terminal event (`done`/`failed`) closes the stream.
#[derive(Debug, Clone)]
pub enum DeepSearchEventDto {
    Progress {
        pages_walked: u32,
        /// Cumulative objects seen — `u64` per the numbers law.
        objects_seen: u64,
        /// ONLY this page's new hits — the UI counts by addition.
        new_hits: Vec<SearchHitDto>,
    },
    Done {
        /// `true` = the walk finished (complete or cap-declared-truncated,
        /// cache committed); `false` = the operator cancelled it — partial,
        /// cache untouched.
        completed: bool,
        pages_walked: u32,
        objects_seen: u64,
        hits_truncated: bool,
        /// The walker hit its page ceiling: everything seen is real and
        /// the cache committed, but the bucket has keys past the ceiling —
        /// declared, never silent.
        page_capped: bool,
    },
    Failed {
        /// Rust-voiced; shown as-is.
        message: String,
    },
}

impl From<DeepSearchEvent> for DeepSearchEventDto {
    fn from(e: DeepSearchEvent) -> Self {
        fn hits(v: Vec<SearchHit>) -> Vec<SearchHitDto> {
            v.into_iter().map(SearchHitDto::from).collect()
        }
        match e {
            DeepSearchEvent::Progress(p) => Self::Progress {
                pages_walked: p.pages_walked,
                objects_seen: p.objects_seen,
                new_hits: hits(p.new_hits),
            },
            DeepSearchEvent::Done {
                completed,
                pages_walked,
                objects_seen,
                hits_truncated,
                page_capped,
            } => Self::Done {
                completed,
                pages_walked,
                objects_seen,
                hits_truncated,
                page_capped,
            },
            DeepSearchEvent::Failed { message } => Self::Failed { message },
        }
    }
}

/// Late/second-query view of a job's terminal state (`DeepSearchState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepSearchStateDto {
    Running,
    Complete,
    Cancelled,
    Failed,
}

impl From<DeepSearchState> for DeepSearchStateDto {
    fn from(s: DeepSearchState) -> Self {
        match s {
            DeepSearchState::Running => Self::Running,
            DeepSearchState::Complete => Self::Complete,
            DeepSearchState::Cancelled => Self::Cancelled,
            DeepSearchState::Failed => Self::Failed,
        }
    }
}

impl ConnectionHandle {
    /// Start the tier-3 deep walk of a bucket's whole key space against
    /// [query][`deep_search::start`]'s matcher. One walk per bucket at a
    /// time (`BucketBusy` refusal otherwise); take the event stream with
    /// [`deep_search_take_events`] right after. The fetcher closure is
    /// built here from the live session (`Connection::deep_fetcher`) — the
    /// closure owns ALL networking; the worker thread only pages.
    pub fn deep_search_start(
        &self,
        bucket_id: String,
        bucket_name: String,
        query: String,
    ) -> Result<DeepSearchStartInfoDto, BridgeError> {
        let fetcher: deep_search::Fetcher = Box::new(self.inner.deep_fetcher(bucket_id.clone()));
        let job_id = deep_search::start(bucket_id, bucket_name, query, fetcher)?;
        Ok(DeepSearchStartInfoDto { job_id })
    }
}

/// Take one job's event stream. Can be called exactly once per job.
///
/// Deliberately INFALLIBLE: a stream-setup fn that returns `Err` surfaces
/// on Dart as an UNHANDLED async error (FRB delivers the Err to the task
/// port, not the stream), so contract violations — unknown job, double
/// take — ride the stream instead as one [`DeepSearchEventDto::Failed`].
///
/// The forwarder thread relays `rx` → sink until the channel closes (the
/// walk sent its terminal and dropped the sender) or `sink.add` fails
/// (Dart receiver gone — cancelled subscription, isolate death). It never
/// blocks on a closed port, so no T013-class wedge exists here; the walk
/// itself keeps running and its terminal state still lands.
pub fn deep_search_take_events(job_id: u64, sink: StreamSink<DeepSearchEventDto>) {
    let rx = match deep_search::take_events(job_id) {
        Ok(rx) => rx,
        Err(e) => {
            let _ = sink.add(DeepSearchEventDto::Failed {
                message: e.to_string(),
            });
            return;
        }
    };
    std::thread::Builder::new()
        .name(format!("deep-search-fwd-{job_id}"))
        .spawn(move || {
            for event in rx {
                if sink.add(DeepSearchEventDto::from(event)).is_err() {
                    break;
                }
            }
            // `rx` exhausted: the walk's terminal event was relayed, so
            // dropping the sink here closes the Dart stream — the
            // one-terminal-event contract's producer half.
        })
        .expect("spawn deep-search event forwarder");
}

/// Late/second-query state of a job (`cancel-as-truth` reads this; never
/// assumes). Unknown job → `Local("no such deep search")`.
pub fn deep_search_state_of(job_id: u64) -> Result<DeepSearchStateDto, BridgeError> {
    Ok(DeepSearchStateDto::from(deep_search::state_of(job_id)?))
}

/// Ask a running walk to stop between pages; `false` = no such running
/// job. The truthful answer still arrives as a `Done(completed: false)`
/// event on the stream.
pub fn deep_search_cancel_walk(job_id: u64) -> bool {
    deep_search::cancel_walk(job_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_dto_maps_progress_fields_and_hits() {
        let hit = SearchHit {
            key: "a/photo.jpg".into(),
            display_name: "photo.jpg".into(),
            file_id: "4_zc3".into(),
            content_length: 11,
            content_type: "image/jpg".into(),
            upload_timestamp: 42,
        };
        let dto = DeepSearchEventDto::from(DeepSearchEvent::Progress(
            app_core::deep_search::DeepSearchProgress {
                pages_walked: 2,
                objects_seen: 5000,
                new_hits: vec![hit],
            },
        ));
        match dto {
            DeepSearchEventDto::Progress {
                pages_walked,
                objects_seen,
                new_hits,
            } => {
                assert_eq!(pages_walked, 2);
                assert_eq!(objects_seen, 5000);
                let hit = &new_hits[0];
                assert_eq!(hit.key, "a/photo.jpg");
                assert_eq!(hit.display_name, "photo.jpg");
                assert_eq!(hit.file_id, "4_zc3");
                assert_eq!(hit.content_length, 11);
                assert_eq!(hit.content_type, "image/jpg");
                assert_eq!(hit.upload_timestamp, 42);
            }
            _ => panic!("expected Progress variant"),
        }
    }

    #[test]
    fn event_dto_maps_done_fields() {
        let dto = DeepSearchEventDto::from(DeepSearchEvent::Done {
            completed: true,
            pages_walked: 7,
            objects_seen: 9999,
            hits_truncated: true,
            page_capped: false,
        });
        match dto {
            DeepSearchEventDto::Done {
                completed,
                pages_walked,
                objects_seen,
                hits_truncated,
                page_capped,
            } => {
                assert!(completed);
                assert_eq!(pages_walked, 7);
                assert_eq!(objects_seen, 9999);
                assert!(hits_truncated);
                assert!(!page_capped);
            }
            _ => panic!("expected Done variant"),
        }
    }

    #[test]
    fn event_dto_maps_failed_message() {
        let dto = DeepSearchEventDto::from(DeepSearchEvent::Failed {
            message: "boom".into(),
        });
        match dto {
            DeepSearchEventDto::Failed { message } => assert_eq!(message, "boom"),
            _ => panic!("expected Failed variant"),
        }
    }

    #[test]
    fn state_dto_maps_all_variants() {
        for (core, bridge) in [
            (DeepSearchState::Running, DeepSearchStateDto::Running),
            (DeepSearchState::Complete, DeepSearchStateDto::Complete),
            (DeepSearchState::Cancelled, DeepSearchStateDto::Cancelled),
            (DeepSearchState::Failed, DeepSearchStateDto::Failed),
        ] {
            assert_eq!(DeepSearchStateDto::from(core), bridge);
        }
    }

    #[test]
    fn deep_search_error_maps_to_local_with_verbatim_display() {
        let e = BridgeError::from(DeepSearchError::BucketBusy);
        match e {
            BridgeError::Local { message } => {
                assert_eq!(message, "a deep search is already running for this bucket")
            }
            _ => panic!("expected Local variant"),
        }
    }

    #[test]
    fn unknown_job_state_of_maps_to_local_display() {
        // u64::MAX never collides with real job ids (registry ids start 0),
        // so this stays offline-safe next to app-core's own tests.
        match deep_search_state_of(u64::MAX) {
            Err(BridgeError::Local { message }) => {
                assert_eq!(message, "no such deep search")
            }
            other => panic!("expected Local no-such-deep-search, got {other:?}"),
        }
    }

    #[test]
    fn cancel_unknown_job_is_false() {
        assert!(!deep_search_cancel_walk(u64::MAX));
    }
}
