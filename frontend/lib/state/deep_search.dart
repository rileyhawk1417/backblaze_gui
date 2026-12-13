import 'package:backblaze_gui/src/rust/api/app_surface.dart';
import 'package:backblaze_gui/src/rust/api/browse_surface.dart' as browse;

/// T018 s3-UI — pure-Dart mirror of the Rust deep-search contract
/// (crates/app-core/src/deep_search.rs). The Flutter UI speaks THIS and
/// only this; the bridge realization (MethodChannel start, `take_events`
/// → StreamSink) lands LAST per the co-location and T013 fire-and-forget
/// cancel laws. Every field below is checked against the Rust source:
/// progress carries cumulative counters plus ONLY the page's new hits,
/// exactly one terminal event closes the stream, and the terminal state
/// is stamped before the terminal event is sent.

/// Per-page progress: cumulative counters plus ONLY this page's new hits
/// (`DeepSearchProgress` in deep_search.rs).
class DeepSearchProgressD extends DeepSearchEventD {
  const DeepSearchProgressD({
    required this.pagesWalked,
    required this.objectsSeen,
    required this.newHits,
  });

  final int pagesWalked;
  final int objectsSeen;
  final List<browse.SearchHitDto> newHits;
}

/// The terminal event. `completed: true` = the walk finished (complete or
/// cap-declared-truncated — the cache holds everything seen); `false` =
/// the operator cancelled it — partial, cache untouched. `pageCapped`
/// means the walk hit its page ceiling: keys past it exist but were never
/// listed (`Done` in deep_search.rs).
class DeepSearchDoneD extends DeepSearchEventD {
  const DeepSearchDoneD({
    required this.completed,
    required this.pagesWalked,
    required this.objectsSeen,
    required this.hitsTruncated,
    required this.pageCapped,
  });

  final bool completed;
  final int pagesWalked;
  final int objectsSeen;
  final bool hitsTruncated;
  final bool pageCapped;
}

/// The walk died mid-flight (fetch error, db commit refusal) — the
/// message is Rust-voiced and shown as-is.
class DeepSearchFailedD extends DeepSearchEventD {
  const DeepSearchFailedD({required this.message});

  final String message;
}

/// The event stream of one job, in order (`DeepSearchEvent` in
/// deep_search.rs).
sealed class DeepSearchEventD {
  const DeepSearchEventD();
}

/// The service's job state (`DeepSearchState` in deep_search.rs). The UI
/// adds `idle` on top — [DeepSearchPhase] — for "no walk at all".
enum DeepSearchStateD { running, complete, cancelled, failed }

/// A start()/cancel() refusal, mirroring `DeepSearchError`. The message
/// is the Rust Display text, carried verbatim for the UI.
enum DeepSearchRefusedKind { bucketBusy, unknownJob, alreadySubscribed }

class DeepSearchRefused implements Exception {
  DeepSearchRefused(this.kind, this.message);

  final DeepSearchRefusedKind kind;
  final String message;

  @override
  String toString() => message;
}

/// One started job: its id plus the one-shot event stream. The stream is
/// single-subscription — exactly what `take_events` hands out across the
/// future bridge.
class DeepSearchStartD {
  const DeepSearchStartD({required this.jobId, required this.events});

  final int jobId;
  final Stream<DeepSearchEventD> events;
}

/// The tier-3 service as the UI sees it. The Rust side owns every hard
/// law (caps declared, commit on completion only, cancel-as-truth,
/// BucketBusy gate); a realization only carries bytes across the bridge.
abstract class DeepSearchService {
  /// Start the walk of [bucket]'s whole key space against [query]. Throws
  /// [DeepSearchRefused] when the bucket already has a running walk.
  Future<DeepSearchStartD> start(BucketDto bucket, String query);

  /// The job's state (cancel-as-truth reads this, never assumes).
  Future<DeepSearchStateD> stateOf(int jobId);

  /// Ask the walk to stop between pages; `false` = no such running job.
  /// The truthful answer still arrives as a Done event on the stream.
  Future<bool> cancel(int jobId);
}

/// The UI's phase machine over the service contract: `idle` is the
/// UI-only "no walk at all" state; the rest mirror [DeepSearchStateD].
enum DeepSearchPhase { idle, running, complete, cancelled, failed }

