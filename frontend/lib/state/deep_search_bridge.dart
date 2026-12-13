import 'package:backblaze_gui/src/rust/api/app_surface.dart'
    show
        BridgeError,
        BridgeError_Local,
        BucketDto,
        ConnectionHandle;
import 'package:backblaze_gui/src/rust/api/deep_search_surface.dart' as ds;

import 'deep_search.dart';

/// T018 s3 bridge — the [DeepSearchService] realization over the frb
/// surface. It carries bytes across the seam: every hard law (page/hit
/// caps, commit-on-completion, cancel-as-truth, the one-walk-per-bucket
/// gate) is the Rust service's. Refusals arrive as `BridgeError.local`
/// carrying the Rust Display sentence and are re-voiced as
/// [DeepSearchRefused] with the matching kind.
///
/// [_connection] is read live at start time — the walk's fetcher pages
/// through the session the handle owns; stateOf/cancel are registry ops
/// and never touch it.
class BridgeDeepSearchService implements DeepSearchService {
  const BridgeDeepSearchService(this.connection);

  final ConnectionHandle? Function() connection;

  @override
  Future<DeepSearchStartD> start(BucketDto bucket, String query) async {
    final handle = connection();
    if (handle == null) {
      throw StateError('deep search needs a live connection');
    }
    final BigInt jobId;
    try {
      jobId = (await handle.deepSearchStart(
        bucketId: bucket.bucketId,
        bucketName: bucket.bucketName,
        query: query,
      )).jobId;
    } on BridgeError catch (e) {
      final refused = refusalOf(e);
      if (refused == null) rethrow;
      throw refused;
    }
    // Take the stream exactly once, immediately: the Rust event channel
    // is unbounded and buffers everything until this take, so no event —
    // not even a tiny-bucket instant terminal — can be missed. The
    // Rust-side forwarder closes the stream after the single terminal
    // event; the UI listens and cancels fire-and-forget (T013 law).
    return DeepSearchStartD(
      jobId: jobId,
      events: ds.deepSearchTakeEvents(jobId: jobId).map(BridgeDeepSearchService.toD),
    );
  }

  @override
  Future<DeepSearchStateD> stateOf(BigInt jobId) async {
    try {
      final dto = await ds.deepSearchStateOf(jobId: jobId);
      return switch (dto) {
        ds.DeepSearchStateDto.running => DeepSearchStateD.running,
        ds.DeepSearchStateDto.complete => DeepSearchStateD.complete,
        ds.DeepSearchStateDto.cancelled => DeepSearchStateD.cancelled,
        ds.DeepSearchStateDto.failed => DeepSearchStateD.failed,
      };
    } on BridgeError catch (e) {
      final refused = refusalOf(e);
      if (refused == null) rethrow;
      throw refused;
    }
  }

  @override
  Future<bool> cancel(BigInt jobId) => ds.deepSearchCancelWalk(jobId: jobId);

  /// Re-voice a bridge refusal as the seam's exception type, or null when
  /// the error is not one of the three deep-search refusals — these ops
  /// are all pre-wire, so anything else cannot arrive and is re-thrown
  /// unchanged rather than mis-voiced.
  static DeepSearchRefused? refusalOf(BridgeError e) {
    if (e is! BridgeError_Local) return null;
    final message = e.message;
    return switch (message) {
      'a deep search is already running for this bucket' => DeepSearchRefused(
        DeepSearchRefusedKind.bucketBusy,
        message,
      ),
      'no such deep search' => DeepSearchRefused(
        DeepSearchRefusedKind.unknownJob,
        message,
      ),
      'deep search already streaming' => DeepSearchRefused(
        DeepSearchRefusedKind.alreadySubscribed,
        message,
      ),
      _ => null,
    };
  }

  static DeepSearchEventD toD(ds.DeepSearchEventDto e) {
    switch (e) {
      case ds.DeepSearchEventDto_Progress():
        return DeepSearchProgressD(
          pagesWalked: e.pagesWalked,
          objectsSeen: e.objectsSeen,
          newHits: e.newHits,
        );
      case ds.DeepSearchEventDto_Done():
        return DeepSearchDoneD(
          completed: e.completed,
          pagesWalked: e.pagesWalked,
          objectsSeen: e.objectsSeen,
          hitsTruncated: e.hitsTruncated,
          pageCapped: e.pageCapped,
        );
      case ds.DeepSearchEventDto_Failed():
        return DeepSearchFailedD(message: e.message);
    }
  }
}
