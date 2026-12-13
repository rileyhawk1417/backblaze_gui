import 'dart:async';

import 'package:flutter/material.dart';

import '../src/rust/api/app_surface.dart';
import '../src/rust/api/browse_surface.dart' as browse;
import '../src/rust/api/config_surface.dart' as config;
import '../src/rust/api/transfer_surface.dart' as transfer;
import '../src/rust/api/trash_surface.dart' as trash;
import '../src/rust/api/vault_surface.dart' as vault;
import '../src/rust/api/versions_surface.dart' as versions;
import '../util/format.dart' show utcDayStamp;
import 'deep_search.dart';

/// T030 s2 — pref key for the UTC day the download-cap wall last hit.
/// Rides the generic preferences seam (the cap itself is typed); the value
/// is a `YYYY-MM-DD` day stamp.
const capHitDayPrefKey = 'download.cap_hit_day';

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

  /// True when the last connect attempt was rejected by B2 itself (401 on
  /// authorize) — the friendly "key was rejected" card instead of raw code
  /// text (T013 S2).
  bool authRejected = false;

  /// Which saved row is currently live (its connection id, set by
  /// connect/restore, cleared by disconnect). The forget flow needs it to
  /// tell the bridge which engine registration to drop in the SAME rust
  /// op — Dart never orchestrates the cross-store delete itself.
  String? liveConnectionId;

  List<BucketDto> buckets = const [];
  BucketDto? selectedBucket;

  List<FileSummaryDto> files = const [];
  String? nextFileName; // cursor for the names listing
  bool loadingFiles = false;
  String? filesError;

  // --- T016 4a: folder drill-down (the browse surface rides T014's
  // cache-serve/freshness walk; the flat [files] listing stays loaded for
  // the download-form sha1 lookup only).
  String browsePrefix = '';
  browse.FolderListingDto? browseListing;
  bool loadingFolder = false;
  String? browseError;

  /// Test seam: a fake answering FolderListingDto without the bridge.
  Future<browse.FolderListingDto> Function(
    BucketDto bucket,
    String prefix, {
    required bool forceRefresh,
  })?
  browseLoader;

  // --- T018 s2: tier-2 cached search (whole bucket, LOCAL cache only).
  // The answer is instant and always labeled — see the results view for
  // the honesty lines (never-searched / cache age / truncated).
  browse.CachedSearchDto? cachedSearch;
  String? cachedSearchQuery;
  bool searchCachedLoading = false;
  String? searchError;

  /// Test seam: a fake answering CachedSearchDto without the bridge.
  Future<browse.CachedSearchDto> Function(BucketDto bucket, String query)?
  searchCachedLoader;

  // --- T018 s3-UI: tier-3 deep search. The UI speaks the pure-Dart seam
  // ([deep_search.dart]); the bridge realization lands LAST (co-location
  // + T013 fire-and-forget cancel). All hard laws — caps declared,
  // commit on completion only, cancel-as-truth, BucketBusy gate — remain
  // the Rust service's; this layer only carries their events to widgets.
  DeepSearchService? deepSearchService;
  DeepSearchPhase deepSearchPhase = DeepSearchPhase.idle;
  int deepSearchPagesWalked = 0;
  /// `u64` from the deep-walk events — `BigInt` per the numbers law.
  BigInt deepSearchObjectsSeen = BigInt.zero;
  int deepSearchHits = 0;
  DeepSearchDoneD? deepSearchDone;
  String? deepSearchError;
  String? deepSearchQuery;
  BigInt? _deepSearchJob;
  StreamSubscription<DeepSearchEventD>? _deepSearchSub;

  // --- T012 slice 2: the transfer engine as a service (D2: Dart is a
  // client). The live session rides both worlds; the stream carries deltas,
  // snapshots carry attach-time truth; the two reconcile in the map below.
  transfer.TransferEngineHandle? engine;
  BigInt? engineConnectionId;
  final Map<BigInt, transfer.JobSnapshotDto> jobs = {};

  /// T016 4c — engine batches (directory fan-outs) with their per-child
  /// membership snapshots. The shells carry attach-time aggregates; the
  /// verbose rows render children live from [jobs] (same JobSnapshotDto),
  /// so progress rides the ordinary event tail.
  final Map<BigInt, transfer.BatchSnapshotDto> batches = {};
  final Map<BigInt, List<transfer.JobSnapshotDto>> batchChildren = {};
  final Map<BigInt, String> retryNotes = {};
  String? engineError;
  bool engineBusy = false;

  /// T015 completion — settled transfer history (History chip on
  /// Transfers). Durable db rows, newest first; [historyLoaded] is the
  /// lazy one-shot so switching chips never re-reads without cause.
  final List<transfer.TransferHistoryRowDto> historyRows = [];
  bool historyLoaded = false;

  /// T030 s1 — app-counted wire usage ([UsageDayDto], newest day first) for
  /// the Connection page card. Durable db rows; an empty list means no wire
  /// traffic has landed yet (the card's honest zero state, never a fake
  /// zero-filled week).
  List<UsageDayDto> usageLedger = [];
  bool usageLoaded = false;
  bool usageLoading = false;

  /// T030 s2 — the user-declared daily download cap (bytes; null = unset,
  /// read from the Backblaze console) plus the UTC day the cap wall last
  /// hit us (`YYYY-MM-DD`). [capHitDay] is a state the card shows, not just
  /// an error line: a mid-flight job failing with `download_cap_exceeded`
  /// stamps today via [maybeStampCapHit].
  BigInt? dailyDownloadCapBytes;
  String? capHitDay;
  bool capLoaded = false;
  bool capLoading = false;
  String? capError;

  /// T028 s4 — the observed recycle truth rides [BucketDto.recycleDays];
  /// a toggle flip errors here, loud, never silently. [recycleBusy] keeps
  /// the toggle inert while a rule update round-trips.
  String? recycleError;
  bool recycleBusy = false;

  /// T028 s4 — the trash page's live walk (no cache law: re-walked on
  /// every load; refresh re-walks). [trashTruncated] carries the honest
  /// prefix flag — the page disables Empty on it, and the bridge refuses
  /// truncated empty walks loud underneath anyway.
  final List<trash.TrashItemDto> trashItems = [];
  bool trashLoading = false;
  bool trashTruncated = false;
  int trashPagesWalked = 0;
  String? trashError;

  /// T029 s1 — the download collision gate (Ask / Skip-identical /
  /// Save-as-new), persisted and read back from the db — never a
  /// remembered write. [configError] carries read/write failures loud.
  config.DownloadCollisionDto? downloadCollision;
  String? configError;

  /// T029 s2 — the last download destination (the confirmed remember-last
  /// policy), persisted as a plain preference. Loaded before the download
  /// confirm shows; written only after a successful enqueue.
  String? downloadDir;
  bool historyLoading = false;
  bool watching = false;
  StreamSubscription<transfer.TransferEventDto>? _eventSub;

  // --- T012 slice 3: the vault surface. One process handle, one backend
  // probe, one saved list; banners carry the D4 loud-degraded notices.
  vault.VaultHandle? _vault;
  vault.VaultStatusDto? vaultStatus;
  List<vault.SavedConnectionDto> savedConnections = const [];
  String? vaultBanner; // restored-connection + degraded notices
  String? vaultError; // save/restore/forget failures — always loud
  bool vaultBusy = false;

  void toggleTheme() {
    themeMode = switch (themeMode) {
      ThemeMode.light => ThemeMode.dark,
      ThemeMode.dark => ThemeMode.system,
      ThemeMode.system => ThemeMode.light,
    };
    notifyListeners();
  }

  bool get isConnected => connection != null;

  /// `connect` → authorize → refresh buckets → (opt-in) persist. Creds are
  /// dev-env prefill or manual entry; `save` hands the key material to the
  /// vault (T009/T012 slice 3) after a successful authorize.
  Future<void> connect(
    String keyId,
    String appKey, {
    bool save = false,
    String? connectionName,
    String? fallbackPassphrase,
  }) async {
    connecting = true;
    connectionError = null;
    authRejected = false;
    notifyListeners();
    try {
      final handle = await ConnectionHandle.connect(
        keyId: keyId,
        appKey: appKey,
      );
      connection?.dispose();
      connection = handle;
      liveConnectionId = keyId;
      profile = await handle.profile();
      await refreshBuckets();
      await attachEngine();
      if (save) {
        await _persistConnection(
          handle,
          keyId: keyId,
          appKey: appKey,
          connectionName: connectionName,
          fallbackPassphrase: fallbackPassphrase,
        );
      }
    } on BridgeError catch (e) {
      if (e is BridgeError_B2 && e.status == 401) authRejected = true;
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
    // FRB 2.13 law: the engine event stream is an async* generator parked on
    // the next ReceivePort event after its last delivery. Awaiting cancel()
    // while the stream is idle never completes — the generator can only honor
    // the cancel by waking for a next event, and an idle engine never sends
    // one (this was the forget hang). Cancel is fire-and-forget; the rust
    // forwarder exits on its next add-failure, or goes down with the engine.
    unawaited(_eventSub?.cancel());
    _eventSub = null;
    watching = false;
    engineConnectionId = null;
    liveConnectionId = null;
    jobs.clear();
    batches.clear();
    batchChildren.clear();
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
        ..addEntries([
          for (final s in await engineHandle.snapshots()) MapEntry(s.jobId, s),
        ]);
      await _pullBatches(engineHandle);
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

  /// Refresh the batch shells + child membership (one quiet child pull per
  /// batch; membership is fixed at enqueue, snapshots give attach truth).
  Future<void> _pullBatches(transfer.TransferEngineHandle handle) async {
    final batchList = await handle.batchSnapshots();
    batches
      ..clear()
      ..addEntries([for (final b in batchList) MapEntry(b.batchId, b)]);
    for (final b in batchList) {
      batchChildren[b.batchId] =
          await handle.batchChildSnapshots(batchId: b.batchId) ?? const [];
    }
  }

  /// Re-fetch attach-time truth (reconnect recovery / manual reconcile).
  Future<void> resyncEngine() async {
    if (!watching) return await attachEngine();
    try {
      jobs
        ..clear()
        ..addEntries([
          for (final s in await engine!.snapshots()) MapEntry(s.jobId, s),
        ]);
      await _pullBatches(engine!);
      engineError = null;
    } on BridgeError catch (e) {
      engineError = describeError(e);
    } finally {
      notifyListeners();
    }
  }

  // --- vault surface (T012 slice 3) ---

  Future<vault.VaultHandle> _vaultHandle() async =>
      _vault ??= await vault.getVault();

  /// Launch hook: probe the backend, list saved rows, and auto-restore when
  /// exactly one saved connection exists and nothing is live (silent
  /// re-auth per the T009 decision). A degraded backend banners before
  /// anything is saved (D4: loud, never silent).
  Future<void> initVault() async {
    vaultBusy = true;
    notifyListeners();
    try {
      vaultStatus = vault.vaultStatus();
      savedConnections = await (await _vaultHandle()).listSavedConnections();
      vaultError = null;
      final candidate = autoRestoreCandidate(
        savedConnections,
        connected: isConnected,
      );
      if (candidate != null) {
        await restoreSaved(
          candidate.connectionId,
          notice: 'Restored "${candidate.displayName}" from last launch',
        );
      }
    } on Object catch (e) {
      vaultError = e.toString();
    } finally {
      vaultBusy = false;
      notifyListeners();
    }
  }

  /// Pure decision seam (tested): auto-restore fires only for exactly one
  /// saved connection while nothing is live.
  static vault.SavedConnectionDto? autoRestoreCandidate(
    List<vault.SavedConnectionDto> saved, {
    required bool connected,
  }) => (!connected && saved.length == 1) ? saved.first : null;

  Future<void> _persistConnection(
    ConnectionHandle handle, {
    required String keyId,
    required String appKey,
    String? connectionName,
    String? fallbackPassphrase,
  }) async {
    try {
      final outcome = await (await _vaultHandle()).saveConnection(
        handle: handle,
        keyId: keyId,
        appKey: appKey,
        displayName: connectionName,
        fallbackPassphrase: fallbackPassphrase,
      );
      // D4: the degraded notice rides the outcome when the fallback was
      // used; the clean keyring path gets an explicit saved confirmation.
      // Either way the user always sees what happened to their key.
      vaultBanner =
          outcome.degraded ??
          'Saved "${outcome.displayName}" — next launch will connect silently.';
      vaultError = null;
      await refreshSaved();
    } on Object catch (e) {
      // Save failure must stay loud: the live connection is kept, but the
      // user is told it will not come back next launch.
      vaultError = 'Saving failed: $e';
    }
  }

  /// Re-authorize a saved connection (DB references + vault secret). The
  /// returned handle takes the same path as a manual connect.
  Future<bool> restoreSaved(String connectionId, {String? notice}) async {
    vaultBusy = true;
    vaultError = null;
    notifyListeners();
    try {
      final handle = await (await _vaultHandle()).restoreConnection(
        connectionId: connectionId,
      );
      connection?.dispose();
      connection = handle;
      liveConnectionId = connectionId;
      profile = await handle.profile();
      await refreshBuckets();
      await attachEngine();
      await refreshSaved();
      vaultBanner = notice;
      return true;
    } on BridgeError catch (e) {
      vaultError = describeError(e);
      return false;
    } on Object catch (e) {
      vaultError = e.toString();
      return false;
    } finally {
      vaultBusy = false;
      notifyListeners();
    }
  }

  Future<void> refreshSaved() async {
    try {
      savedConnections = await (await _vaultHandle()).listSavedConnections();
    } on Object catch (e) {
      vaultError = e.toString();
    }
  }

  /// Re-validate a saved key WITHOUT making it live (row verb "Re-check
  /// key", T013 law: edit = re-validate + re-save). The bridge does the
  /// full authorize round-trip and stamps last-used; the temporary handle
  /// is disposed — live state is untouched.
  Future<bool> recheckSaved(String connectionId) async {
    vaultBusy = true;
    vaultError = null;
    authRejected = false;
    notifyListeners();
    try {
      final handle = await (await _vaultHandle()).restoreConnection(
        connectionId: connectionId,
      );
      await handle.profile();
      handle.dispose();
      await refreshSaved();
      vaultBanner =
          'Re-checked "${_savedName(connectionId)}" — the key still works.';
      return true;
    } on BridgeError catch (e) {
      if (e is BridgeError_B2 && e.status == 401) authRejected = true;
      vaultError = describeError(e);
      return false;
    } on Object catch (e) {
      vaultError = e.toString();
      return false;
    } finally {
      vaultBusy = false;
      notifyListeners();
    }
  }

  /// T013 S2 edit mode: re-validate a saved row and re-stash its key —
  /// WITHOUT changing the live connection (selection law: only an explicit
  /// "Use here" moves it). An empty [appKey] re-checks the stored key via
  /// [recheckSaved]; a typed key authorizes FRESH (temp handle, disposed),
  /// saved through the existing bridge op with the row's locked name on it
  /// (row-first, then secret — the op owns that order and stamps last-used).
  /// The key id is the row's identity and stays locked: retargeting a row to
  /// new credentials is forget + re-add, not an edit.
  Future<bool> revalidateSaved(
    vault.SavedConnectionDto row, {
    String? appKey,
    String? fallbackPassphrase,
  }) async {
    final empty = appKey == null || appKey.isEmpty;
    if (empty) return recheckSaved(row.connectionId);
    vaultBusy = true;
    vaultError = null;
    authRejected = false;
    notifyListeners();
    ConnectionHandle? temp;
    try {
      // Validate first: the round-trip decides before anything is stored.
      temp = await ConnectionHandle.connect(keyId: row.keyId, appKey: appKey);
      await (await _vaultHandle()).saveConnection(
        handle: temp,
        keyId: row.keyId,
        appKey: appKey,
        displayName: row.displayName, // edit law: locked
        fallbackPassphrase: fallbackPassphrase,
      );
      await refreshSaved();
      vaultBanner = 'Key re-checked and saved for "${row.displayName}".';
      vaultError = null;
      return true;
    } on BridgeError catch (e) {
      if (e is BridgeError_B2 && e.status == 401) authRejected = true;
      vaultError = describeError(e);
      return false;
    } on Object catch (e) {
      vaultError = e.toString();
      return false;
    } finally {
      try {
        temp?.dispose();
      } on Object {
        // Dispose is best-effort; validation outcome is what matters.
      }
      vaultBusy = false;
      notifyListeners();
    }
  }

  String _savedName(String connectionId) {
    for (final saved in savedConnections) {
      if (saved.connectionId == connectionId) return saved.displayName;
    }
    return connectionId;
  }

  /// Drop persistence for one connection through the bridge's SINGLE rust
  /// op (the T013 seam): detach-if-live → vault delete → row delete,
  /// device-local by law (Backblaze keeps the key — only this device
  /// forgets it). Partial failure is loud; clean forget gets the honest
  /// banner. Forgetting the live connection also unwinds the shell's
  /// attach state — selection only ever moves by explicit user action.
  Future<void> forgetSaved(String connectionId) async {
    // Loud guard: two forgets in flight would double-delete the same seams
    // (row gone from under the second, detach both sides) — surface instead
    // of silently racing.
    if (vaultBusy) {
      vaultError ??= 'A vault action is still running — wait for it to finish.';
      notifyListeners();
      return;
    }
    final wasLive = liveConnectionId == connectionId;
    final name = _savedName(connectionId);
    vaultBusy = true;
    notifyListeners();
    try {
      try {
        final outcome = await (await _vaultHandle()).forgetConnection(
          connectionId: connectionId,
          engineConnectionId: wasLive ? engineConnectionId : null,
        );
        if (outcome.warnings.isEmpty) {
          vaultError = null;
          vaultBanner =
              'Forgotten "$name" — Backblaze keeps the key; this device forgets it.';
        } else {
          vaultError =
              'Forget had partial failures: ${outcome.warnings.join(' — ')}';
        }
      } on Object catch (e) {
        vaultError = e.toString();
      }
      await refreshSaved();
      if (wasLive) await disconnect();
    } finally {
      vaultBusy = false;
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
        // T030 s1 — a completed settle just moved wire bytes; the usage
        // card's ledger should say so. Cancelled/failed lands nothing.
        if (outcome is transfer.JobOutcomeDto_Completed) {
          unawaited(refreshUsage());
        }
      case transfer.TransferEventDto_Failed(:final jobId, :final error):
        // T030 s2 — a mid-flight cap wall is a state, not just an error:
        // stamp today so the usage card shows it.
        maybeStampCapHit(error);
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

  /// T029 s3 — the dialog's planning surface: the cached subtree under
  /// [keyPrefix] mapped to mirrored rel paths with the walk's numbering
  /// (rust-side truth). Nothing hashes, nothing writes, no destination
  /// needed — the dialog checks destination-relative existence client-side.
  Future<transfer.DirectoryDownloadPreviewDto?> previewDownloadDirectory({
    required String bucketId,
    required String keyPrefix,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final preview = await engineHandle.previewDownloadDirectory(
        engineConnectionId: engineId,
        bucketId: bucketId,
        keyPrefix: keyPrefix,
      );
      engineError = null;
      return preview;
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
      return null;
    }
  }

  /// T029 s3 — the PLANNED directory download: the dialog decided every
  /// child (the enqueue-time gate); a decision key the walk no longer sees
  /// fails loud rust-side and the dialog must be reopened.
  Future<transfer.EnqueuedDirectoryDownloadDto?>
  enqueueDownloadDirectoryPlanned({
    required String bucketId,
    required String keyPrefix,
    required String destinationDir,
    required List<transfer.DirectoryChildDecisionDto> decisions,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final out = await engineHandle.enqueueDownloadDirectoryPlanned(
        engineConnectionId: engineId,
        bucketId: bucketId,
        keyPrefix: keyPrefix,
        destinationDir: destinationDir,
        decisions: decisions,
      );
      engineError = null;
      return out;
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
      return null;
    } finally {
      notifyListeners();
    }
  }

  /// Enqueue a download. `expectedSha1` should come from the listing row
  /// (T004 integrity law); destination null keeps bytes in the receipt.
  /// `bucketId` rides metadata into the engine's history row.
  Future<BigInt?> enqueueDownload({
    required String bucketId,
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
        bucketId: bucketId,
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

  /// T016 4b — server-side copy of ONE file. No source delete ever:
  /// accumulation is the law, the destination name is already minted by
  /// the dialog (collision auto-rename) before this fires.
  Future<BigInt?> enqueueCopyFile({
    required String bucketId,
    required String fileId,
    required String sourceFileName,
    required String destFileName,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final id = await engineHandle.enqueueCopyFile(
        engineConnectionId: engineId,
        bucketId: bucketId,
        sourceFileId: fileId,
        sourceFileName: sourceFileName,
        destFileName: destFileName,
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

  /// T016 4b — server-side move of ONE file (copy, then the current
  /// source version is removed; older versions stay in the source list).
  Future<BigInt?> enqueueMoveFile({
    required String bucketId,
    required String fileId,
    required String sourceFileName,
    required String destFileName,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final id = await engineHandle.enqueueMoveFile(
        engineConnectionId: engineId,
        bucketId: bucketId,
        sourceFileId: fileId,
        sourceFileName: sourceFileName,
        destFileName: destFileName,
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

  /// T016 4b — rename ONE file in place (the move dialog with the name
  /// field prefilled; the old name keeps its version history).
  Future<BigInt?> enqueueRenameFile({
    required String bucketId,
    required String fileId,
    required String sourceFileName,
    required String destFileName,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final id = await engineHandle.enqueueRenameFile(
        engineConnectionId: engineId,
        bucketId: bucketId,
        sourceFileId: fileId,
        sourceFileName: sourceFileName,
        destFileName: destFileName,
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

  /// T016 4b — server-side folder COPY: the move's fan-out with the
  /// delete leg never set. [renames] carries per-child leaf overrides
  /// (rel path under [keyPrefix] → minted leaf) from the dialog's
  /// collision auto-rename.
  Future<BigInt?> enqueueCopyDirectory({
    required String bucketId,
    required String keyPrefix,
    required String newPrefix,
    Map<String, String> renames = const {},
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final id = await engineHandle.enqueueCopyDirectory(
        engineConnectionId: engineId,
        bucketId: bucketId,
        keyPrefix: keyPrefix,
        newPrefix: newPrefix,
        renames: renames,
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

  /// T016 — server-side folder MOVE: one copy+delete child per cached
  /// row; [renames] carries per-child leaf overrides as in the copy.
  Future<BigInt?> enqueueMoveDirectory({
    required String bucketId,
    required String keyPrefix,
    required String newPrefix,
    Map<String, String> renames = const {},
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final id = await engineHandle.enqueueMoveDirectory(
        engineConnectionId: engineId,
        bucketId: bucketId,
        keyPrefix: keyPrefix,
        newPrefix: newPrefix,
        renames: renames,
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

  /// Bridge-only listing for dialog preflights (T016 4b): the SAME walk
  /// law as [openFolder] (cache-serve + auto-refresh-on-stale) but it
  /// never mutates the browse state — the dialog owns its own snapshots.
  /// Null means no connection or no bucket.
  Future<browse.FolderListingDto?> listFolderQuiet(
    String prefix, {
    bool forceRefresh = false,
  }) async {
    final bucket = selectedBucket;
    final handle = connection;
    if (bucket == null || handle == null) return null;
    return handle.listFolder(
      bucketId: bucket.bucketId,
      prefix: prefix,
      forceRefresh: forceRefresh,
    );
  }

  /// T017 UI slice — one key's version stack, walked LIVE per the slice-1
  /// law (no cache). Null means no connection/bucket or a refused walk —
  /// the capability gate refuses LOUD (BridgeError) and its sentence lands
  /// in the page banner.
  Future<versions.VersionListingDto?> listFileVersions(
    String bucketId,
    String key,
  ) async {
    final handle = connection;
    if (handle == null || bucketId.isEmpty) {
      engineError = 'no connection to list version history against';
      notifyListeners();
      return null;
    }
    try {
      return await handle.listFileVersions(bucketId: bucketId, key: key);
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
      return null;
    }
  }

  /// T017 UI slice — restore ONE version: the engine copies its content
  /// in as a NEW version of the same key (pure-copy accumulation law; the
  /// previous head survives). Returns the job id when enqueued.
  Future<BigInt?> restoreVersion({
    required String bucketId,
    required String key,
    required String versionFileId,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return null;
    }
    try {
      final id = await engineHandle.enqueueRestoreVersion(
        engineConnectionId: engineId,
        bucketId: bucketId,
        key: key,
        versionFileId: versionFileId,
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

  /// T017 UI slice — remove the key's newest hide marker (b2 unhide
  /// semantics); the name lists again. Nothing is copied.
  Future<void> unhideVersion({
    required String bucketId,
    required String key,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return;
    }
    try {
      await engineHandle.unhideFile(
        engineConnectionId: engineId,
        bucketId: bucketId,
        key: key,
      );
      engineError = null;
    } on BridgeError catch (e) {
      engineError = describeError(e);
    } finally {
      notifyListeners();
    }
  }

  /// T017 UI slice — permanent delete of ONE key: the frozen-plan engine
  /// job (slice 3) destroys every version incl. its hide marker. Returns
  /// true when the job was enqueued.
  Future<bool> deleteKeyPermanently({
    required String bucketId,
    required String key,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return false;
    }
    try {
      await engineHandle.enqueueDeleteKeyPermanently(
        engineConnectionId: engineId,
        bucketId: bucketId,
        key: key,
      );
      engineError = null;
      return true;
    } on BridgeError catch (e) {
      engineError = describeError(e);
      return false;
    } finally {
      notifyListeners();
    }
  }

  /// T028 s4 — the delete-verb swap's engine route: park the head under
  /// `trash/<key>`, delete the original's stack — ONE TrashMove job.
  Future<bool> deleteKeyToTrash({
    required String bucketId,
    required String key,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return false;
    }
    try {
      await engineHandle.enqueueDeleteToTrash(
        engineConnectionId: engineId,
        bucketId: bucketId,
        key: key,
      );
      engineError = null;
      return true;
    } on BridgeError catch (e) {
      engineError = describeError(e);
      return false;
    } finally {
      notifyListeners();
    }
  }

  /// T028 s4 — restore the pinned trash version: a pure B2-side copy back
  /// under the original name; the trash copy stays for its timer.
  Future<bool> restoreFromTrash({
    required String bucketId,
    required String trashKey,
    required String trashFileId,
  }) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return false;
    }
    try {
      await engineHandle.enqueueRestoreFromTrash(
        engineConnectionId: engineId,
        bucketId: bucketId,
        trashKey: trashKey,
        trashFileId: trashFileId,
      );
      engineError = null;
      return true;
    } on BridgeError catch (e) {
      engineError = describeError(e);
      return false;
    } finally {
      notifyListeners();
    }
  }

  /// T028 s4 — empty the trash: one perm-delete job per listed key. The
  /// bridge refuses truncated walks loud; this wrapper surfaces it in the
  /// ordinary engine-error sentence path.
  Future<bool> emptyTrash({required String bucketId}) async {
    final engineHandle = engine;
    final engineId = engineConnectionId;
    if (engineHandle == null || engineId == null) {
      engineError = 'engine is not attached';
      notifyListeners();
      return false;
    }
    try {
      await engineHandle.enqueueEmptyTrash(
        engineConnectionId: engineId,
        bucketId: bucketId,
      );
      engineError = null;
      return true;
    } on BridgeError catch (e) {
      engineError = describeError(e);
      return false;
    } finally {
      notifyListeners();
    }
  }

  /// T028 s4 — the connection-page recycle toggle. Fires, then re-walks
  /// the bucket list so the switch reflects OBSERVED truth (never a
  /// remembered flip); [recycleError] carries any refusal loud.
  Future<bool> setRecycle({
    required String bucketId,
    required bool enabled,
  }) async {
    final handle = connection;
    if (handle == null) return false;
    recycleBusy = true;
    recycleError = null;
    notifyListeners();
    try {
      await handle.setRecycle(bucketId: bucketId, enabled: enabled);
      refreshBuckets();
      return true;
    } on BridgeError catch (e) {
      recycleError = describeError(e);
      return false;
    } finally {
      recycleBusy = false;
      notifyListeners();
    }
  }

  /// T028 s4 — the live trash walk for the Trash page. Fresh every call
  /// (contents change with every delete/restore/purge); honest prefix
  /// flag on [trashTruncated].
  Future<void> loadTrash({required String bucketId}) async {
    final handle = connection;
    if (handle == null) return;
    trashLoading = true;
    trashError = null;
    notifyListeners();
    try {
      final listing = await handle.listTrash(bucketId: bucketId);
      trashItems
        ..clear()
        ..addAll(listing.items);
      trashTruncated = listing.truncated;
      trashPagesWalked = listing.pagesWalked;
    } on BridgeError catch (e) {
      trashError = describeError(e);
    } finally {
      trashLoading = false;
      notifyListeners();
    }
  }

  /// T029 s2 — persist the destination this download actually used.
  Future<void> setDownloadDir(String dir) async {
    try {
      await config.setConfig(key: 'download.last_destination', value: dir);
      downloadDir = dir;
    } catch (e) {
      // Remembering is an affordance, not the transfer — a failed write
      // never blocks the download; the next dialog just re-asks.
      configError = 'could not remember the destination: $e';
    }
    notifyListeners();
  }

  /// T029 s2 — read the remembered destination (loud on failure). Called
  /// by the download confirm before its dialog shows.
  Future<void> loadDownloadDir() async {
    try {
      downloadDir = await config.getConfig(key: 'download.last_destination');
      configError = null;
    } catch (e) {
      configError = 'could not read the settings database: $e';
    }
    notifyListeners();
  }

  /// The observed recycle state for a bucket — `Some(purge days)` on,
  /// null off. Drives the verb swap + the connection-page switches.
  int? recycleDaysOf(String bucketId) {
    final handle = connection;
    if (handle == null) return null;
    for (final b in buckets) {
      if (b.bucketId == bucketId) return b.recycleDays;
    }
    return null;
  }

  /// T029 s1 — read the persisted gate mode (db-backed; the card calls
  /// this on first build). Never a remembered write: the answer is the
  /// read-back truth every time. Any failure surfaces loud in
  /// [configError] — a config read never throws into the shell.
  Future<void> loadDownloadCollision() async {
    try {
      downloadCollision = await config.getDownloadCollision();
      configError = null;
    } on BridgeError catch (e) {
      configError = describeError(e);
    } catch (e) {
      configError = 'could not read the settings database: $e';
    }
    notifyListeners();
  }

  /// T029 s1 — persist the chosen default, then re-read (observed truth
  /// law, same as the recycle toggle): success is claimed only when the
  /// read-back equals what was sent.
  Future<bool> setDownloadCollision(config.DownloadCollisionDto mode) async {
    try {
      await config.setDownloadCollision(mode: mode);
      await loadDownloadCollision();
      return configError == null && downloadCollision == mode;
    } on BridgeError catch (e) {
      configError = describeError(e);
      notifyListeners();
      return false;
    } catch (e) {
      configError = 'could not write the setting: $e';
      notifyListeners();
      return false;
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

  // --- batch verbs (T016 4c) --- the batch-retry law: retry_batch_failed
  // requeues ONLY the failed children; pause/resume/cancel fan out to all.

  Future<void> pauseBatch(BigInt batchId) async {
    try {
      await engine?.pauseBatch(batchId: batchId);
      await _refreshBatchShell(batchId);
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
    }
  }

  Future<void> resumeBatch(BigInt batchId) async {
    try {
      await engine?.resumeBatch(batchId: batchId);
      await _refreshBatchShell(batchId);
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
    }
  }

  Future<void> cancelBatch(BigInt batchId) async {
    try {
      await engine?.cancelBatch(batchId: batchId);
      await _refreshBatchShell(batchId);
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
    }
  }

  /// "Retry failed…" — nothing queued or running is disturbed; fresh
  /// attempts only for the children that failed (T015 law).
  Future<void> retryBatchFailed(BigInt batchId) async {
    try {
      await engine?.retryBatchFailed(batchId: batchId);
      await _refreshBatchShell(batchId);
    } on BridgeError catch (e) {
      engineError = describeError(e);
      notifyListeners();
    }
  }

  /// One-shell refresh after a verb: the pill updates even before the
  /// children's events arrive (shells are the attach-time truth).
  Future<void> _refreshBatchShell(BigInt batchId) async {
    final engineHandle = engine;
    if (engineHandle == null) return;
    batches[batchId] = await engineHandle.batchSnapshot(batchId: batchId);
    batchChildren[batchId] =
        await engineHandle.batchChildSnapshots(batchId: batchId) ?? const [];
    notifyListeners();
  }

  /// T015 completion — the History chip's one-shot read. Never touches the
  /// live jobs map and never needs a connection; a failed read leaves the
  /// (loud) engineError untouched and marks loaded so the row shows
  /// instead of spinning forever.
  Future<void> refreshHistory() async {
    if (historyLoaded || historyLoading) return;
    historyLoading = true;
    notifyListeners();
    try {
      final rows = await transfer.listTransferHistory(limit: 200);
      historyRows
        ..clear()
        ..addAll(rows);
      historyLoaded = true;
    } finally {
      historyLoading = false;
      notifyListeners();
    }
  }

  /// T030 s1 — usage ledger read for the Connection page card. Unlike the
  /// history one-shot this re-reads on demand (completed transfers must
  /// add up); concurrent calls collapse on the same guard pattern.
  Future<void> refreshUsage() async {
    if (usageLoading) return;
    usageLoading = true;
    notifyListeners();
    try {
      final rows = await usageDays(days: 7);
      usageLedger = rows;
      usageLoaded = true;
    } finally {
      usageLoading = false;
      notifyListeners();
    }
  }

  /// T030 s2 — read the declared cap + cap-hit day (gate-card pattern:
  /// first build only; writes re-read through [setDailyCap]). A failed
  /// surface shows loud in [capError], never throws into the shell.
  Future<void> loadDailyCap() async {
    if (capLoading) return;
    capLoading = true;
    notifyListeners();
    try {
      final cap = await config.getDailyDownloadCap();
      final hit = await config.getConfig(key: capHitDayPrefKey);
      dailyDownloadCapBytes = cap;
      capHitDay = hit;
      capLoaded = true;
      capError = null;
    } on BridgeError catch (e) {
      capError = describeError(e);
    } catch (e) {
      capError = 'could not read the settings database: $e';
    } finally {
      capLoading = false;
      notifyListeners();
    }
  }

  /// Persist the cap (bytes; null clears it), then re-read — observed
  /// truth law, same as the collision gate. True only when the read-back
  /// equals what was sent.
  Future<bool> setDailyCap(BigInt? bytes) async {
    try {
      await config.setDailyDownloadCap(capBytes: bytes);
      await loadDailyCap();
      return capError == null && dailyDownloadCapBytes == bytes;
    } on BridgeError catch (e) {
      capError = describeError(e);
    } catch (e) {
      capError = 'could not save the cap: $e';
    }
    notifyListeners();
    return false;
  }

  /// T030 s2 — a mid-flight job failing with the download-cap code stamps
  /// today so the usage card shows the wall as state. The failure text is
  /// the engine's raw rendered message (`b2 error 403 (code): …`) — the
  /// code survives verbatim into events and history rows, so matching it
  /// is exact. A stamp write failing is swallowed: the event itself already
  /// surfaced loud, and the next cap failure retries the stamp.
  void maybeStampCapHit(String errorText) {
    if (!errorText.contains('download_cap_exceeded')) return;
    final today = utcDayStamp(DateTime.now());
    if (capHitDay == today) return;
    capHitDay = today;
    notifyListeners();
    unawaited(() async {
      try {
        await config.setConfig(key: capHitDayPrefKey, value: today);
      } catch (_) {
        // best-effort by law; the in-memory day still shows the wall.
      }
    }());
  }

  Future<void> refreshBuckets() async {
    final handle = connection;
    if (handle == null) return;
    try {
      final fresh = await handle.listBuckets();
      buckets = fresh;
      final stillThere =
          selectedBucket != null &&
          fresh.any((b) => b.bucketId == selectedBucket!.bucketId);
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
    _clearBrowse();
    notifyListeners();
    await _loadFiles(reset: true);
    await openFolder('');
  }

  /// T016 4a: walk/drill into [prefix] (a folder chip tap, or the same
  /// prefix with `forceRefresh` for the explicit refresh button). The
  /// freshness law lives app-core-side; the UI just shows what comes back
  /// — cache-served or walked — and surfaces truncation honestly.
  Future<void> openFolder(String prefix, {bool forceRefresh = false}) async {
    final bucket = selectedBucket;
    final handle = connection;
    if (bucket == null || handle == null) return;
    if (!forceRefresh &&
        prefix == browsePrefix &&
        browseListing != null &&
        !loadingFolder) {
      return;
    }
    loadingFolder = true;
    browseError = null;
    notifyListeners();
    try {
      final listing = browseLoader != null
          ? await browseLoader!(bucket, prefix, forceRefresh: forceRefresh)
          : await handle.listFolder(
              bucketId: bucket.bucketId,
              prefix: prefix,
              forceRefresh: forceRefresh,
            );
      // Trust the walk's normalization: the stored key IS what the server
      // answered for (never a locally-reconstructed prefix).
      browsePrefix = listing.prefix;
      browseListing = listing;
    } on BridgeError catch (e) {
      browseError = describeError(e);
    } finally {
      loadingFolder = false;
      notifyListeners();
    }
  }

  /// T018 s2 — tier-2 search: instant, cache-only substring match across
  /// the selected bucket's cached keys. True when an answer is in (any
  /// answer, including empty); errors surface in [searchError] and keep
  /// the previous result untouched. Never touches the wire — only tier
  /// 3's deep walk (not built yet) can claim absence.
  Future<bool> searchBucketCached(String query) async {
    final bucket = selectedBucket;
    final handle = connection;
    if (bucket == null || handle == null) return false;
    searchCachedLoading = true;
    searchError = null;
    notifyListeners();
    try {
      final result = searchCachedLoader != null
          ? await searchCachedLoader!(bucket, query)
          : await handle.searchBucketCached(
              bucketId: bucket.bucketId,
              query: query,
            );
      cachedSearch = result;
      cachedSearchQuery = result.query;
      return true;
    } on BridgeError catch (e) {
      searchError = describeError(e);
    } finally {
      searchCachedLoading = false;
      notifyListeners();
    }
    return false;
  }

  /// Back to the folder view from the results card (the search field
  /// keeps its text — the user may rerun or widen the query).
  void clearSearch() {
    // Leaving the card stops a running deep walk: closing is the
    // operator's answer, and a half-walked bucket gains nothing anyway
    // (the Rust side commits on completion only). The truthful terminal
    // lands on the dead subscription; state resets with the view.
    if (deepSearchPhase == DeepSearchPhase.running) {
      unawaited(cancelDeepSearch());
    }
    cachedSearch = null;
    cachedSearchQuery = null;
    searchError = null;
    deepSearchPhase = DeepSearchPhase.idle;
    deepSearchError = null;
    deepSearchDone = null;
    _deepSearchSub?.cancel();
    _deepSearchSub = null;
    _deepSearchJob = null;
    notifyListeners();
  }

  /// T018 s3-UI — tier-3 deep search: walk the bucket's whole key space
  /// with live progress, cancel between pages, and honest terminals. The
  /// walk is the Rust service's own; on completion it commits to the
  /// object cache, so the refreshed tier-2 card IS the deep result set
  /// (fresh stamp included). False when the start was refused.
  Future<bool> startDeepSearch(BucketDto bucket, String query) async {
    final service = deepSearchService;
    if (service == null) return false;
    if (deepSearchPhase == DeepSearchPhase.running) {
      deepSearchError = 'a deep search is already running for this bucket';
      notifyListeners();
      return false;
    }
    deepSearchError = null;
    deepSearchDone = null;
    deepSearchQuery = query;
    deepSearchPagesWalked = 0;
    deepSearchObjectsSeen = BigInt.zero;
    deepSearchHits = 0;
    notifyListeners();
    try {
      final started = await service.start(bucket, query);
      _deepSearchJob = started.jobId;
      deepSearchPhase = DeepSearchPhase.running;
      notifyListeners();
      _deepSearchSub = started.events.listen(
        _onDeepSearchEvent,
        // The contract says exactly one terminal event closes the stream;
        // a naked close is a violated promise and must read as failure.
        onDone: () {
          if (deepSearchPhase == DeepSearchPhase.running) {
            deepSearchPhase = DeepSearchPhase.failed;
            deepSearchError = 'deep search stream ended without a terminal '
                'event';
            notifyListeners();
          }
        },
      );
      return true;
    } on DeepSearchRefused catch (e) {
      deepSearchError = e.message;
      notifyListeners();
      return false;
    } on Object catch (e) {
      // Not a start refusal (e.g. no live connection): show it and stay
      // idle — never let a launcher tap crash the shell.
      deepSearchError = e.toString();
      notifyListeners();
      return false;
    }
  }

  /// Ask the walk to stop between pages. No local phase flip — the only
  /// truth is the Done(completed: false) event the service emits after.
  Future<void> cancelDeepSearch() async {
    final job = _deepSearchJob;
    final service = deepSearchService;
    if (service == null || job == null) return;
    await service.cancel(job);
  }

  void _onDeepSearchEvent(DeepSearchEventD event) {
    switch (event) {
      case DeepSearchProgressD(
        :final pagesWalked,
        :final objectsSeen,
        :final newHits,
      ):
        deepSearchPhase = DeepSearchPhase.running;
        deepSearchPagesWalked = pagesWalked;
        deepSearchObjectsSeen = objectsSeen;
        deepSearchHits += newHits.length;
        notifyListeners();
      case DeepSearchDoneD(
        :final completed,
        :final pagesWalked,
        :final objectsSeen,
      ):
        // hitsTruncated / pageCapped ride [deepSearchDone] to the card —
        // the state layer binds only what it stores.
        _deepSearchSub?.cancel();
        _deepSearchSub = null;
        deepSearchDone = event;
        deepSearchPagesWalked = pagesWalked;
        deepSearchObjectsSeen = objectsSeen;
        deepSearchPhase = completed
            ? DeepSearchPhase.complete
            : DeepSearchPhase.cancelled;
        notifyListeners();
        if (completed) {
          // The walk just committed what it read — re-run the tier-2
          // search so the card shows the fresh cache (stamp included).
          // hits/page-caps ride the SAME Done event and the re-search.
          final q = deepSearchQuery;
          if (q != null && q.isNotEmpty) {
            unawaited(searchBucketCached(q));
          }
        }
      case DeepSearchFailedD(:final message):
        _deepSearchSub?.cancel();
        _deepSearchSub = null;
        deepSearchPhase = DeepSearchPhase.failed;
        deepSearchError = message;
        notifyListeners();
    }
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
    _clearBrowse();
  }

  void _clearBrowse() {
    browsePrefix = '';
    browseListing = null;
    browseError = null;
    // A bucket/folder change or disconnect leaves a stale search visible
    // otherwise — a search over one bucket must not greet the next.
    cachedSearch = null;
    cachedSearchQuery = null;
    searchError = null;
  }

  /// One place turns the taxonomy into user-facing text. Per-variant so the
  /// b2 code and Retry-After never get flattened into a wall of text.
  static String describeError(BridgeError e) => switch (e) {
    BridgeError_B2(
      :final status,
      :final code,
      :final message,
      :final retryAfter,
    ) =>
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
  const AppStateScope({
    super.key,
    required AppState notifier,
    required super.child,
  }) : super(notifier: notifier);

  static AppState of(BuildContext context, {bool listen = true}) {
    final scope = listen
        ? context.dependOnInheritedWidgetOfExactType<AppStateScope>()
        : context.getInheritedWidgetOfExactType<AppStateScope>();
    assert(scope!.notifier != null, 'AppStateScope missing above');
    return scope!.notifier!;
  }
}
