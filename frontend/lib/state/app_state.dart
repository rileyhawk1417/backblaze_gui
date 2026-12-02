import 'dart:async';

import 'package:flutter/material.dart';

import '../src/rust/api/app_surface.dart';
import '../src/rust/api/transfer_surface.dart' as transfer;

/// Slice-1 state: one live connection + the storage browser.
///
/// Deliberately no state library — ChangeNotifier + InheritedNotifier covers
/// the shell; the T010 engine brings its own event model later, and this
/// state will hang off THAT, not the other way around.
class AppState extends ChangeNotifier {
  ThemeMode themeMode = ThemeMode.system;

  ConnectionHandle? connection;
  ConnectionProfileDto? profile;
  String? connectionError;
  bool connecting = false;

  List<BucketDto> buckets = const [];
  BucketDto? selectedBucket;

  List<FileSummaryDto> files = const [];
  String? nextFileName; // cursor for the names listing
  bool loadingFiles = false;
  String? filesError;

  // --- T012 slice 2: the transfer engine as a service (D2: Dart is a
  // client). The live session rides both worlds; the stream carries deltas,
  // snapshots carry attach-time truth; the two reconcile in the map below.
  transfer.TransferEngineHandle? engine;
  BigInt? engineConnectionId;
  final Map<BigInt, transfer.JobSnapshotDto> jobs = {};
  final Map<BigInt, String> retryNotes = {};
  String? engineError;
  bool engineBusy = false;
  bool watching = false;
  StreamSubscription<transfer.TransferEventDto>? _eventSub;

  void toggleTheme() {
    themeMode = switch (themeMode) {
      ThemeMode.light => ThemeMode.dark,
      ThemeMode.dark => ThemeMode.system,
      ThemeMode.system => ThemeMode.light,
    };
    notifyListeners();
  }

  bool get isConnected => connection != null;

  /// `connect` → authorize → refresh buckets. Creds are dev-env prefill or
  /// manual entry here; the T009 vault replaces this handoff slice-3.
  Future<void> connect(String keyId, String appKey) async {
    connecting = true;
    connectionError = null;
    notifyListeners();
    try {
      final handle = await ConnectionHandle.connect(keyId: keyId, appKey: appKey);
      connection?.dispose();
      connection = handle;
      profile = await handle.profile();
      await refreshBuckets();
      await attachEngine();
    } on BridgeError catch (e) {
      connectionError = describeError(e);
    } on Object catch (e) {
      connectionError = e.toString();
    } finally {
      connecting = false;
      notifyListeners();
    }
  }

  Future<void> disconnect() async {
    // Detach the engine registration first — in-flight jobs fail loud by
    // design (app-core), so the user sees them, not a silent zombie task.
    final engineId = engineConnectionId;
    final engineHandle = engine;
    if (engineId != null && engineHandle != null) {
      try {
        await engineHandle.detachConnection(engineConnectionId: engineId);
      } on Object {
        // detached already, or the engine is gone — nothing to do
      }
    }
    await _eventSub?.cancel();
    _eventSub = null;
    watching = false;
    engineConnectionId = null;
    jobs.clear();
    retryNotes.clear();
    connection?.dispose();
    connection = null;
    profile = null;
    buckets = const [];
    selectedBucket = null;
    _clearFiles();
    notifyListeners();
  }

  // --- engine surface (T012 slice 2) ---

  /// Attach the process-wide engine to the live connection and start
  /// consuming events. Subscribe-first, then snapshot: no delta is lost
  /// between the list and the tail (the snapshot carries attach-time truth;
  /// anything after subscribe applies on top of it).
  Future<void> attachEngine() async {
    final handle = connection;
    if (handle == null) return;
    engineBusy = true;
    notifyListeners();
    try {
      engine ??= await transfer.getTransferEngine();
      final engineHandle = engine!;
      engineConnectionId = await handle.attachToEngine(engine: engineHandle);
      if (!watching) {
        _eventSub = engineHandle.watchEngineEvents().listen(
          _onEngineEvent,
          onError: (Object e) {
            // The broadcast channel never closes; an error here is
            // transport-level and heals on the next attach.
            engineError = e.toString();
            watching = false;
            notifyListeners();
          },
        );
        watching = true;
      }
      jobs
        ..clear()
        ..addEntries([for (final s in await engineHandle.snapshots()) MapEntry(s.jobId, s)]);
      engineError = null;
    } on BridgeError catch (e) {
      engineError = describeError(e);
    } on Object catch (e) {
      engineError = e.toString();
    } finally {
      engineBusy = false;
      notifyListeners();
    }
  }

  /// Re-fetch attach-time truth (reconnect recovery / manual reconcile).
  Future<void> resyncEngine() async {
    if (!watching) return await attachEngine();
    try {
      jobs
        ..clear()
        ..addEntries([for (final s in await engine!.snapshots()) MapEntry(s.jobId, s)]);
      engineError = null;
    } on BridgeError catch (e) {
      engineError = describeError(e);
    } finally {
      notifyListeners();
    }
  }

  /// Test/replay seam: run one engine event through the reducer without
  /// the stream. The stream listener calls exactly this.
  void applyEngineEvent(transfer.TransferEventDto ev) => _onEngineEvent(ev);

  /// The one reducer that folds stream events into the snapshot map.
  /// Events patch, they never rebuild unrelated fields — the snapshot map
  /// stays attach-time truth + applied deltas.
  void _onEngineEvent(transfer.TransferEventDto ev) {
    switch (ev) {
      case transfer.TransferEventDto_Queued(
        :final jobId,
        :final connectionId,
        :final name,
        :final kind,
      ):
        jobs[jobId] = transfer.JobSnapshotDto(
          jobId: jobId,
          kind: kind,
          connectionId: connectionId,
          name: name,
          state: transfer.JobStateDto.queued,
          bytesTotal: BigInt.zero,
          bytesDone: BigInt.zero,
          attempts: 0,
        );
        retryNotes.remove(jobId);
      case transfer.TransferEventDto_StateChanged(:final jobId, :final to):
        _patchJob(jobId, state: to);
      case transfer.TransferEventDto_Progress(
        :final jobId,
        :final bytesDone,
        :final bytesTotal,
      ):
        _patchJob(jobId, bytesDone: bytesDone, bytesTotal: bytesTotal);
      case transfer.TransferEventDto_RetryScheduled(
        :final jobId,
        :final attempt,
        :final delayMs,
        :final reason,
      ):
        retryNotes[jobId] = 'retry $attempt after ${delayMs}ms — $reason';
      case transfer.TransferEventDto_Completed(:final jobId, :final outcome):
        final state = switch (outcome) {
          transfer.JobOutcomeDto_Completed() => transfer.JobStateDto.done,
          transfer.JobOutcomeDto_Cancelled() => transfer.JobStateDto.done,
          transfer.JobOutcomeDto_Failed() => transfer.JobStateDto.failed,
        };
        _patchJob(jobId, state: state, outcome: outcome);
      case transfer.TransferEventDto_Failed(:final jobId, :final error):
        _patchJob(
          jobId,
          state: transfer.JobStateDto.failed,
          outcome: transfer.JobOutcomeDto.failed(message: error),
        );
    }
    notifyListeners();
  }

  void _patchJob(
    BigInt jobId, {
    transfer.JobStateDto? state,
    transfer.JobOutcomeDto? outcome,
    BigInt? bytesDone,
    BigInt? bytesTotal,
  }) {
    final old = jobs[jobId];
    if (old == null) return; // attach raced ahead of us — next snapshot wins
    final transfer.JobOutcomeDto? keepOutcome = outcome ?? old.outcome;
    final transfer.JobStateDto newState = state ?? old.state;
    // done/failed states keep their outcome — a later patch never downgrades it
    jobs[jobId] = transfer.JobSnapshotDto(
      jobId: old.jobId,
      kind: old.kind,
      connectionId: old.connectionId,
      name: old.name,
      state: newState,
      outcome: keepOutcome,
      bytesTotal: bytesTotal ?? old.bytesTotal,
      bytesDone: bytesDone ?? old.bytesDone,
      attempts: old.attempts,
    );
  }

  /// Enqueue an upload through the engine. Bucket/file/sha1 come from the
  /// browse UI; the path is local-disk truth the caller owns.
  Future<BigInt?> enqueueUpload({
    required String bucketId,
    required String fileName,
    required String contentType,
    required String sourcePath,
    String? expectedSha1,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final id = await engineHandle.enqueueUploadFile(
        engineConnectionId: engineId,
        bucketId: bucketId,
        fileName: fileName,
        contentType: contentType,
        sourcePath: sourcePath,
        expectedSha1: expectedSha1,
      );
      engineError = null;
      return id;
    } on BridgeError catch (e) {
      engineError = describeError(e);
      return null;
    } finally {
      notifyListeners();
    }
  }

  /// Enqueue a download. `expectedSha1` should come from the listing row
  /// (T004 integrity law); destination null keeps bytes in the receipt.
  Future<BigInt?> enqueueDownload({
    required String fileId,
    required String fileName,
    required String expectedSha1,
    String? destination,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final id = await engineHandle.enqueueDownload(
        engineConnectionId: engineId,
        fileId: fileId,
        fileName: fileName,
        expectedSha1: expectedSha1,
        destination: destination,
      );
      engineError = null;
      return id;
    } on BridgeError catch (e) {
      engineError = describeError(e);
      return null;
    } finally {
      notifyListeners();
    }
  }

  Future<void> pauseJob(BigInt jobId) async {
    try {
      await engine?.pauseJob(jobId: jobId);
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
    }
  }

  Future<void> resumeJob(BigInt jobId) async {
    try {
      await engine?.resumeJob(jobId: jobId);
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
    }
  }

  Future<void> cancelJob(BigInt jobId) async {
    try {
      await engine?.cancelJob(jobId: jobId);
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
    }
  }

  Future<void> requeueJob(BigInt jobId) async {
    try {
      await engine?.requeueJob(jobId: jobId);
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
    }
  }

  Future<void> refreshBuckets() async {
    final handle = connection;
    if (handle == null) return;
    try {
      final fresh = await handle.listBuckets();
      buckets = fresh;
      final stillThere =
          selectedBucket != null && fresh.any((b) => b.bucketId == selectedBucket!.bucketId);
      if (!stillThere) {
        selectedBucket = null;
        _clearFiles();
      }
    } on BridgeError catch (e) {
      filesError = describeError(e);
    } finally {
      notifyListeners();
    }
  }

  Future<void> selectBucket(BucketDto bucket) async {
    selectedBucket = bucket;
    notifyListeners();
    await _loadFiles(reset: true);
  }

  Future<void> loadMoreFiles() async {
    if (nextFileName == null || loadingFiles) return;
    await _loadFiles(reset: false);
  }

  Future<void> _loadFiles({required bool reset}) async {
    final handle = connection;
    final bucket = selectedBucket;
    if (handle == null || bucket == null) return;
    loadingFiles = true;
    filesError = null;
    notifyListeners();
    try {
      final listing = await handle.listFiles(
        bucketId: bucket.bucketId,
        startFileName: reset ? null : nextFileName,
        maxFileCount: 100,
      );
      files = reset ? listing.files : [...files, ...listing.files];
      nextFileName = listing.nextFileName;
    } on BridgeError catch (e) {
      filesError = describeError(e);
    } finally {
      loadingFiles = false;
      notifyListeners();
    }
  }

  void _clearFiles() {
    files = const [];
    nextFileName = null;
    filesError = null;
  }

  /// One place turns the taxonomy into user-facing text. Per-variant so the
  /// b2 code and Retry-After never get flattened into a wall of text.
  static String describeError(BridgeError e) => switch (e) {
        BridgeError_B2(:final status, :final code, :final message, :final retryAfter) =>
          "B2 $status $code: $message"
              "${retryAfter != null ? " (retry after ${retryAfter}s)" : ""}",
        BridgeError_Transport(:final message) => "Network failure: $message",
        BridgeError_InvalidResponse(:final what) =>
          "Malformed B2 response ($what) — this is a bug, please report it",
        BridgeError_Local(:final message) => "Local error: $message",
      };
}

/// InheritedNotifier plumbing so pages read [AppState] either listening or
/// read-only without an extra dependency.
class AppStateScope extends InheritedNotifier<AppState> {
  const AppStateScope({super.key, required AppState notifier, required super.child})
      : super(notifier: notifier);

  static AppState of(BuildContext context, {bool listen = true}) {
    final scope = listen
        ? context.dependOnInheritedWidgetOfExactType<AppStateScope>()
        : context.getInheritedWidgetOfExactType<AppStateScope>();
    assert(scope!.notifier != null, 'AppStateScope missing above');
    return scope!.notifier!;
  }
}
