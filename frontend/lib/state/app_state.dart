import 'package:flutter/material.dart';

import '../src/rust/api/app_surface.dart';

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
    connection?.dispose();
    connection = null;
    profile = null;
    buckets = const [];
    selectedBucket = null;
    _clearFiles();
    notifyListeners();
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
