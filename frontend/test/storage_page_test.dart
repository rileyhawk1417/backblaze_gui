import 'dart:async';

import 'package:backblaze_gui/pages/storage_page.dart';
import 'package:backblaze_gui/src/rust/api/app_surface.dart';
import 'package:backblaze_gui/src/rust/api/browse_surface.dart' as browse;
import 'package:backblaze_gui/src/rust/api/versions_surface.dart' as versions;
import 'package:backblaze_gui/state/app_state.dart';
import 'package:backblaze_gui/state/deep_search.dart';
import 'package:backblaze_gui/util/format.dart';
import 'package:flutter/material.dart';

import 'package:flutter_test/flutter_test.dart';

/// T016 UI slice 4a — the Storage page drill-down + the floating row verb
/// Popover, offline only: the bridge is faked through the openFolder
/// override (the browseLoader seam), no FFI, no keyring. Navigation,
/// truncation honesty, and the popover law (row keeps its size; menu
/// floats; verbs sit disabled until 4b) are the things under test.
BucketDto _bucket(String id, String name) => BucketDto(
  bucketId: id,
  bucketName: name,
  bucketType: 'allPrivate',
  recycleDays: null,
  canWriteBuckets: true,
);

browse.FileEntryDto _file(
  String key, {
  BigInt? size,
  String type = 'application/pdf',
}) => browse.FileEntryDto(
  key: key,
  displayName: key.split('/').last,
  fileId: 'file4-$key',
  contentLength: size ?? BigInt.zero,
  contentSha1: 'digest-4-$key',
  contentType: type,
  uploadTimestamp: BigInt.from(1733400000000),
);

browse.FolderListingDto _listing(
  String prefix, {
  List<String> folders = const [],
  List<browse.FileEntryDto> files = const [],
  bool truncated = false,
}) => browse.FolderListingDto(
  prefix: prefix,
  folders: folders,
  files: files,
  fromCache: false,
  truncated: truncated,
  pagesWalked: 2,
);

browse.SearchHitDto _hit(String key, {BigInt? size}) => browse.SearchHitDto(
  key: key,
  displayName: key.split('/').last,
  fileId: 'file4-$key',
  contentLength: size ?? BigInt.from(2048),
  contentType: 'application/pdf',
  uploadTimestamp: BigInt.from(1733400000000),
);

browse.CachedSearchDto _search(
  String query, {
  List<browse.SearchHitDto> hits = const [],
  bool truncated = false,
  BigInt? cacheAgeSecs,
}) => browse.CachedSearchDto(
  bucketId: 'b1',
  query: query,
  hits: hits,
  truncated: truncated,
  cacheAgeSecs: cacheAgeSecs,
);

/// Fakes the browse walk; `connection` stays null so no other bridge call
/// can fire — the pane only reads fields and taps route through the
/// override.
class FakeAppState extends AppState {
  final List<(String, bool)> folderCalls = [];
  browse.FolderListingDto? nextListing;

  // 4b: quiet preflight listings by prefix + enqueue captures.
  final Map<String, browse.FolderListingDto> quietByPrefix = {};
  final List<String> quietCalls = [];
  final List<(String, String)> copyCalls = []; // (sourceFileName, destFileName)
  final List<(String, String)> moveCalls = [];
  final List<(String, String)> renameCalls = [];
  final List<(String, String, Map<String, String>)> dirMoves = [];
  final List<(String, String, Map<String, String>)> dirCopies = [];

  @override
  Future<void> openFolder(String prefix, {bool forceRefresh = false}) async {
    folderCalls.add((prefix, forceRefresh));
    browsePrefix = prefix;
    browseListing = nextListing;
    notifyListeners();
  }

  @override
  Future<browse.FolderListingDto?> listFolderQuiet(
    String prefix, {
    bool forceRefresh = false,
  }) async {
    quietCalls.add(prefix);
    return quietByPrefix[prefix];
  }

  @override
  Future<BigInt?> enqueueCopyFile({
    required String bucketId,
    required String fileId,
    required String sourceFileName,
    required String destFileName,
  }) async {
    copyCalls.add((sourceFileName, destFileName));
    return BigInt.one;
  }

  @override
  Future<BigInt?> enqueueMoveFile({
    required String bucketId,
    required String fileId,
    required String sourceFileName,
    required String destFileName,
  }) async {
    moveCalls.add((sourceFileName, destFileName));
    return BigInt.one;
  }

  @override
  Future<BigInt?> enqueueRenameFile({
    required String bucketId,
    required String fileId,
    required String sourceFileName,
    required String destFileName,
  }) async {
    renameCalls.add((sourceFileName, destFileName));
    return BigInt.one;
  }

  @override
  Future<BigInt?> enqueueMoveDirectory({
    required String bucketId,
    required String keyPrefix,
    required String newPrefix,
    Map<String, String> renames = const {},
  }) async {
    dirMoves.add((keyPrefix, newPrefix, renames));
    return BigInt.one;
  }

  @override
  Future<BigInt?> enqueueCopyDirectory({
    required String bucketId,
    required String keyPrefix,
    required String newPrefix,
    Map<String, String> renames = const {},
  }) async {
    dirCopies.add((keyPrefix, newPrefix, renames));
    return BigInt.one;
  }

  // T017 UI slice: version-history captures + canned live walks.
  final Map<String, versions.VersionListingDto> versionListings = {};
  final List<String> versionWalkKeys = [];
  final List<String> restoreCalls = []; // versionFileIds
  final List<String> unhideCalls = [];
  final List<String> permDeleteCalls = [];

  @override
  Future<versions.VersionListingDto?> listFileVersions(
    String bucketId,
    String key,
  ) async {
    versionWalkKeys.add(key);
    return versionListings[key];
  }

  @override
  Future<BigInt?> restoreVersion({
    required String bucketId,
    required String key,
    required String versionFileId,
  }) async {
    restoreCalls.add(versionFileId);
    return BigInt.one;
  }

  @override
  Future<void> unhideVersion({
    required String bucketId,
    required String key,
  }) async {
    unhideCalls.add(key);
    engineError = null;
  }

  @override
  Future<bool> deleteKeyPermanently({
    required String bucketId,
    required String key,
  }) async {
    permDeleteCalls.add(key);
    return true;
  }

  // T018 s2: cached-search captures + canned answer.
  final List<String> searchCalls = [];
  browse.CachedSearchDto? nextSearch;

  @override
  Future<bool> searchBucketCached(String query) async {
    searchCalls.add(query);
    final r = nextSearch;
    if (r == null) return false;
    cachedSearch = r;
    cachedSearchQuery = r.query;
    notifyListeners();
    return true;
  }
}

/// Real [AppState.selectBucket] (bridge early-returns on the null handle),
/// then the pane under a scope.
Future<FakeAppState> _pumpPane(
  WidgetTester tester, {
  required browse.FolderListingDto rootListing,
}) async {
  final state = FakeAppState();
  state.nextListing = rootListing;
  await state.selectBucket(_bucket('b1', 'warehouse'));
  expect(state.folderCalls.first, ('', false));
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: AppStateScope(
          notifier: state,
          child: FilesPane(state: state),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return state;
}

/// Pumps the pane, runs the cached search that answers empty, wires the
/// fake deep service, returns both (state, fake).
Future<(FakeAppState, FakeDeepSearch)> _pumpEmptyResults(
  WidgetTester tester,
) async {
  final state = await _pumpPane(
    tester,
    rootListing: _listing('', files: [_file('readme-1.txt')]),
  );
  final deep = FakeDeepSearch();
  state.deepSearchService = deep;
  state.nextSearch = _search('secrets', hits: const [], cacheAgeSecs: null);
  await state.searchBucketCached('secrets');
  await tester.pumpAndSettle();
  return (state, deep);
}

/// Drives the pure-Dart deep-search seam by hand. start() hands the UI a
/// single-subscription controller the test emits into (sync microtask
/// steps — fake-async law: no real IO, no zone-crossing streams); cancel
/// is recorded, never a phase flip (cancel-as-truth = the Done event).
class FakeDeepSearch implements DeepSearchService {
  final List<(String, String)> startCalls = []; // (bucketId, query)
  final List<BigInt> cancelCalls = [];
  DeepSearchRefused? nextRefusal;

  final Map<BigInt, StreamController<DeepSearchEventD>> _controllers = {};
  int _seq = 0;

  void emit(BigInt jobId, DeepSearchEventD event) {
    final c = _controllers[jobId]!;
    c.add(event);
    // The contract: exactly one terminal event closes the stream from
    // the producer side — mirror that, or onDone would never fire.
    if (event is DeepSearchDoneD || event is DeepSearchFailedD) {
      c.close();
    }
  }

  @override
  Future<DeepSearchStartD> start(BucketDto bucket, String query) async {
    startCalls.add((bucket.bucketId, query));
    final refused = nextRefusal;
    if (refused != null) throw refused;
    final id = BigInt.from(++_seq);
    final c = StreamController<DeepSearchEventD>();
    _controllers[id] = c;
    return DeepSearchStartD(jobId: id, events: c.stream);
  }

  @override
  Future<DeepSearchStateD> stateOf(BigInt jobId) async => DeepSearchStateD.running;

  @override
  Future<bool> cancel(BigInt jobId) async {
    cancelCalls.add(jobId);
    return true;
  }
}

void main() {
  testWidgets(
    'T018 tier-2: results card speaks its cache scope, icon search, close',
    (tester) async {
      final state = await _pumpPane(
        tester,
        rootListing: _listing('', files: [_file('readme-1.txt')]),
      );
      state.nextSearch = _search(
        'note',
        hits: [_hit('a/guide.pdf'), _hit('b/notebook.txt')],
        cacheAgeSecs: BigInt.from(42),
      );

      await tester.enterText(find.byType(TextField), 'note');
      await tester
          .pump(); // the icon's enabled state rebuilds on the field's value
      await tester.tap(find.byIcon(Icons.search));
      await tester.pumpAndSettle();

      expect(state.searchCalls.single, 'note');
      // The hit rows + the honesty lines (age, scoped title).
      expect(find.text('Cached results for “note”'), findsOneWidget);
      expect(find.textContaining('last listed 42s ago'), findsOneWidget);
      expect(find.text('guide.pdf'), findsOneWidget);
      expect(find.text('notebook.txt'), findsOneWidget);
      // Crumbs are hidden while results are up — no cross-context stranding.
      expect(find.text('warehouse'), findsNothing);

      // ✕ returns to the folder view.
      await tester.tap(find.byIcon(Icons.close));
      await tester.pumpAndSettle();
      expect(find.text('readme-1.txt'), findsOneWidget);
      expect(find.text('warehouse'), findsOneWidget);
    },
  );

  testWidgets('T018 tier-2: empty cache answers honestly, NEVER absence', (
    tester,
  ) async {
    final state = await _pumpPane(
      tester,
      rootListing: _listing('', files: [_file('readme-1.txt')]),
    );
    state.nextSearch = _search('secrets', hits: const [], cacheAgeSecs: null);

    await tester.enterText(find.byType(TextField), 'secrets');
    await tester.pump(); // settle the value→builder frame before the IME action
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();

    expect(state.searchCalls.single, 'secrets');
    // The never-walked case is spelled out — empty here proves nothing.
    expect(find.textContaining('hasn’t been listed yet'), findsOneWidget);
    expect(find.textContaining('proves '), findsOneWidget);
    // The tier-3 pointer names the deep walk; the view never says
    // "not found" or "there are no such objects".
    expect(find.textContaining('deep search (T018 tier 3)'), findsOneWidget);
    expect(find.textContaining('not found'), findsNothing);
  });

  testWidgets('T018 tier-2: declared truncation is a visible line', (
    tester,
  ) async {
    final state = await _pumpPane(
      tester,
      rootListing: _listing('', files: [_file('readme-1.txt')]),
    );
    state.nextSearch = _search(
      'e',
      hits: [_hit('a/one.txt')],
      truncated: true,
      cacheAgeSecs: BigInt.from(42),
    );

    await tester.enterText(find.byType(TextField), 'e');
    // The suffix/search buttons derive their enabled state from the
    // field's text at BUILD time — give the scheduled frame a pump before
    // tapping, or the tap lands on a not-yet-rebuilt disabled button.
    await tester.pump();
    await tester.tap(find.byIcon(Icons.search));
    await tester.pumpAndSettle();

    expect(find.textContaining('Cut at the 1-hit limit'), findsOneWidget);
  });

  testWidgets(
    'T018 tier-2: hitting a row opens the hit folder and closes results',
    (tester) async {
      final state = await _pumpPane(
        tester,
        rootListing: _listing('', files: [_file('readme-1.txt')]),
      );
      state.nextSearch = _search('plan', hits: [_hit('docs/deep/plan.md')]);
      state.nextListing = _listing(
        'docs/deep/',
        files: [_file('docs/deep/plan.md')],
      );

      await tester.enterText(find.byType(TextField), 'plan');
      await tester
          .pump(); // the icon's enabled state rebuilds on the field's value
      await tester.tap(find.byIcon(Icons.search));
      await tester.pumpAndSettle();
      expect(find.text('plan.md'), findsOneWidget);

      await tester.tap(find.text('plan.md'));
      await tester.pumpAndSettle();
      expect(state.folderCalls.last, ('docs/deep/', false));
      expect(state.cachedSearch, isNull);
      // Back in folder mode, the hit's own row is there.
      expect(find.text('plan.md'), findsOneWidget);
    },
  );

  testWidgets('T018 tier-1: typing filters the folder and names its scope', (
    tester,
  ) async {
    final state = await _pumpPane(
      tester,
      rootListing: _listing(
        '',
        files: [_file('readme-1.txt'), _file('notes-2.md')],
      ),
    );
    expect(find.text('readme-1.txt'), findsOneWidget);

    await tester.enterText(find.byType(TextField), 'note');
    await tester.pumpAndSettle();

    expect(find.text('notes-2.md'), findsOneWidget);
    expect(find.text('readme-1.txt'), findsNothing);
    expect(state.searchCalls, isEmpty); // no tier-2 ran — editing filters
    expect(find.textContaining('Filtering this folder'), findsOneWidget);
    expect(find.textContaining('1 of 2 rows'), findsOneWidget);
    expect(find.textContaining('NOT the whole bucket'), findsOneWidget);
  });

  testWidgets('drill-down: root listing, folder rows, crumb navigation', (
    tester,
  ) async {
    final state = await _pumpPane(
      tester,
      rootListing: _listing(
        '',
        folders: ['assets/', 'raw/'],
        files: [_file('readme-1.txt', size: BigInt.from(512))],
      ),
    );

    // Root: the bucket crumb + folder rows + the file's honest size.
    expect(find.text('warehouse'), findsOneWidget);
    expect(find.text('assets/'), findsOneWidget);
    expect(find.text('raw/'), findsOneWidget);
    expect(find.text('512 B'), findsOneWidget);

    // Tap a folder row → openFolder with the joined prefix.
    await tester.tap(find.text('assets/'));
    await tester.pumpAndSettle();
    expect(state.folderCalls.last, ('assets/', false));

    state.nextListing = _listing('assets/', folders: ['photos/']);
    await state.openFolder('assets/');
    await tester.pumpAndSettle();
    expect(find.text('photos/'), findsOneWidget);
    expect(find.text('raw/'), findsNothing);

    // Deeper by row tap, then back up via the crumb chips.
    await tester.tap(find.text('photos/'));
    await tester.pumpAndSettle();
    expect(find.text('warehouse'), findsOneWidget); // bucket crumb persists
    await tester.tap(find.text('assets'));
    await tester.pumpAndSettle();
    expect(state.folderCalls.last, ('assets/', false));
    await tester.tap(find.text('warehouse'));
    await tester.pumpAndSettle();
    expect(state.folderCalls.last, ('', false));
  });

  testWidgets('truncated walks surface the honesty banner (T014 law)', (
    tester,
  ) async {
    await _pumpPane(
      tester,
      rootListing: _listing(
        '',
        files: [_file('readme-1.txt')],
        truncated: true,
      ),
    );
    expect(
      find.textContaining('truncated prefix of the real one'),
      findsOneWidget,
    );
  });

  testWidgets('refresh re-opens the current prefix with forceRefresh', (
    tester,
  ) async {
    final state = await _pumpPane(tester, rootListing: _listing('docs/'));
    state.browsePrefix = 'docs/';
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Refresh folder'));
    await tester.pumpAndSettle();
    expect(state.folderCalls.last, ('docs/', true));
  });

  testWidgets('verb Popover floats; row height unchanged; verbs disabled '
      'until 4b wires them', (tester) async {
    final state = await _pumpPane(
      tester,
      rootListing: _listing(
        '',
        folders: ['assets/'],
        files: [_file('keynote-v2.pdf', size: BigInt.from(50_000_000))],
      ),
    );
    state.quietByPrefix[''] = _listing('', folders: ['raw/']);

    final rowBefore = tester.getRect(find.text('keynote-v2.pdf'));

    // The kebab is transparent-but-tappable until hover by design.
    await tester.tap(find.byKey(const ValueKey('kebab:file:keynote-v2.pdf')));
    await tester.pumpAndSettle();

    // The five verbs render in the floating menu; the row rect is the
    // SAME rect as before the menu opened (popover law). The two T017
    // file-only verbs ride the file menu too.
    expect(find.text('Copy…'), findsOneWidget);
    expect(find.text('Move…'), findsOneWidget);
    expect(find.text('Rename…'), findsOneWidget);
    expect(find.text('Version history…'), findsOneWidget);
    expect(find.text('Permanently delete…'), findsOneWidget);
    final rowDuring = tester.getRect(find.text('keynote-v2.pdf'));
    expect(rowDuring, rowBefore);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(find.text('Copy…'), findsNothing);

    // Copy… is wired since 4b: it pops the menu and opens the dialog,
    // which preflights the destination (quiet walk) before enabling
    // the confirm button.
    await tester.tap(find.byKey(const ValueKey('kebab:file:keynote-v2.pdf')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Copy…'));
    await tester.pumpAndSettle();
    expect(
      find.text('Copy keynote-v2.pdf to '),
      findsOneWidget,
      reason: 'the informative dialog, not an immediate enqueue',
    );
    expect(state.quietCalls, contains(''));

    // The full route: walk into raw/, confirm — the plan lands as the
    // enqueueCopyFile verb with the joined destination key.
    state.quietByPrefix['raw/'] = _listing('raw/');
    await tester.tap(find.byKey(const Key('dest-sub:raw')));
    await tester.pumpAndSettle();
    expect(find.text('Copy keynote-v2.pdf to raw/'), findsOneWidget);
    expect(find.text('Copy file'), findsOneWidget);
    await tester.tap(find.byKey(const Key('verb-confirm')));
    await tester.pumpAndSettle();
    expect(state.copyCalls.single, ('keynote-v2.pdf', 'raw/keynote-v2.pdf'));
    expect(state.engineError, isNull);

    // Outside tap closes the menu; the row is still there afterwards.
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(find.text('Copy…'), findsNothing);
    expect(find.text('keynote-v2.pdf'), findsOneWidget);

    // Folder rows stay on the fan-out set: no history, no delete verb —
    // those are file-row-only (T017 UI slice law).
    await tester.tap(find.byKey(const ValueKey('kebab:folder:assets/')));
    await tester.pumpAndSettle();
    expect(find.text('Copy…'), findsOneWidget);
    expect(find.text('Version history…'), findsNothing);
    expect(find.text('Permanently delete…'), findsNothing);
  });

  testWidgets(
    'version-history verb: menu → live walk renders rows → confirm captures the versionFileId for a restore',
    (tester) async {
      tester.view.physicalSize = const Size(1400, 2000);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);
      final state = await _pumpPane(
        tester,
        rootListing: _listing(
          '',
          files: [_file('keynote-v2.pdf', size: BigInt.from(50_000_000))],
        ),
      );
      final tsOlder = BigInt.from(1690000000000);
      versions.VersionRowDto vrow(
        String id,
        BigInt ts, {
        bool marker = false,
      }) => versions.VersionRowDto(
        fileId: id,
        key: 'keynote-v2.pdf',
        displayName: 'keynote-v2.pdf',
        deleteMarker: marker,
        action: marker ? 'hide' : 'upload',
        contentLength: BigInt.from(50_000_000),
        contentSha1: 'sha-$id',
        contentType: 'application/pdf',
        uploadTimestamp: ts,
      );
      state.versionListings['keynote-v2.pdf'] = versions.VersionListingDto(
        key: 'keynote-v2.pdf',
        rows: [
          vrow('v-head', BigInt.from(1700000100000)),
          vrow('v-older', BigInt.from(1690000000000)),
        ],
        truncated: false,
        pagesWalked: 1,
      );

      await tester.tap(find.byKey(const ValueKey('kebab:file:keynote-v2.pdf')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Version history…'));
      await tester.pumpAndSettle();
      expect(state.versionWalkKeys, ['keynote-v2.pdf']);
      expect(find.text('Version history — keynote-v2.pdf'), findsOneWidget);
      expect(
        find.text('2 versions · newest first · 95.4 MiB stored'),
        findsOneWidget,
      );

      // Expand the older row, restore it — the confirm dialog carries the
      // accumulation language and the confirm captures the fileId.
      await tester.tap(find.text(tsOlder.prettyTimestampMs()));
      await tester.pump();

      await tester.tap(find.text('Restore this file version'));
      await tester.pumpAndSettle();
      expect(find.textContaining('back in as a NEW version'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Restore'));
      await tester.pumpAndSettle();
      expect(state.restoreCalls, ['v-older']);
      expect(find.textContaining('Restore queued'), findsOneWidget);

      // Close the dialog — the walk stays LIVE (second open re-walks).
      await tester.tap(find.byIcon(Icons.close));
      await tester.pumpAndSettle();
      expect(find.text('Version history — keynote-v2.pdf'), findsNothing);
    },
  );

  testWidgets(
    'permanent-delete verb from the row: the two-step confirm walks the same live stack and captures the key',
    (tester) async {
      tester.view.physicalSize = const Size(1400, 2000);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);
      final state = await _pumpPane(
        tester,
        rootListing: _listing(
          '',
          files: [_file('keynote-v2.pdf', size: BigInt.from(50_000_000))],
        ),
      );
      state.versionListings['keynote-v2.pdf'] = versions.VersionListingDto(
        key: 'keynote-v2.pdf',
        rows: [
          versions.VersionRowDto(
            fileId: 'v-marker',
            key: 'keynote-v2.pdf',
            displayName: 'keynote-v2.pdf',
            deleteMarker: true,
            action: 'hide',
            contentLength: BigInt.zero,
            contentSha1: 'sha-marker',
            contentType: '',
            uploadTimestamp: BigInt.from(1700000100000),
          ),
          versions.VersionRowDto(
            fileId: 'v-content',
            key: 'keynote-v2.pdf',
            displayName: 'keynote-v2.pdf',
            deleteMarker: false,
            action: 'upload',
            contentLength: BigInt.from(50_000_000),
            contentSha1: 'sha-c',
            contentType: 'application/pdf',
            uploadTimestamp: BigInt.from(1690000000000),
          ),
        ],
        truncated: false,
        pagesWalked: 1,
      );

      await tester.tap(find.byKey(const ValueKey('kebab:file:keynote-v2.pdf')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Permanently delete…'));
      await tester.pumpAndSettle();
      // Step 1 names the exact key + the honest count from the LIVE walk
      // (2 rows incl. the hide marker) and the real bytes back.
      expect(find.text('"keynote-v2.pdf"'), findsOneWidget);
      expect(
        find.textContaining('2 versions will be destroyed'),
        findsOneWidget,
      );
      expect(find.textContaining('1 hide marker row'), findsOneWidget);
      expect(find.textContaining('Frees about 47.7'), findsOneWidget);

      await tester.tap(find.text('Review and confirm'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('NO undo and NO copy survives'),
        findsOneWidget,
      );
      await tester.tap(find.text('Permanently delete 2 versions'));
      await tester.pumpAndSettle();
      expect(state.permDeleteCalls, ['keynote-v2.pdf']);
    },
  );

  testWidgets('folder rows carry the same Popover trigger', (tester) async {
    await _pumpPane(tester, rootListing: _listing('', folders: ['assets/']));
    await tester.tap(find.byKey(const ValueKey('kebab:folder:assets/')));
    await tester.pumpAndSettle();
    expect(find.text('Copy…'), findsOneWidget);
    // T029 s3: folder rows carry the planned-download verb.
    expect(find.text('Download folder…'), findsOneWidget);
  });

  // T014 s2 — pagination law over a MOCKED entries-scale listing (2,500
  // files, one folder): explicit page controls, never 2k-plus rows at once.
  testWidgets(
    'T014 s2: 2,500-file folder pages 200 at a time with page controls',
    (tester) async {
      final files = List<browse.FileEntryDto>.generate(
        2500,
        (i) => _file('docs/f${i.toString().padLeft(5, '0')}.txt'),
      );
      await _pumpPane(tester, rootListing: _listing('docs/', files: files));
      await tester.pumpAndSettle();

      // Page 1 only: the bar says 1-200 of 2,500 and the boundary is exact
      // — f00200 IS page 2's first row, never page 1's last.
      expect(find.textContaining('Files page 1 of 13'), findsOneWidget);
      expect(find.textContaining('1–200 of 2,500'), findsOneWidget);
      expect(find.text('f00000.txt'), findsOneWidget);
      expect(find.text('f00200.txt'), findsNothing);
      expect(find.textContaining('Files page 1 of 13'), findsOneWidget);
      expect(find.textContaining('1–200 of 2,500'), findsOneWidget);

      // Next → files 201–400 on page 2; f00199 stays behind on page 1.
      await tester.tap(find.byTooltip('Next page'));
      await tester.pumpAndSettle();
      expect(find.text('f00199.txt'), findsNothing);
      expect(find.text('f00200.txt'), findsOneWidget);
      expect(find.textContaining('Files page 2 of 13'), findsOneWidget);
      expect(find.textContaining('201–400 of 2,500'), findsOneWidget);

      // Last → the honest remainder (100 files on page 13).
      await tester.tap(find.byTooltip('Last page'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Files page 13 of 13'), findsOneWidget);
      expect(find.textContaining('2,401–2,500 of 2,500'), findsOneWidget);
      // The list mounts lazily — only the window of rows on screen
      // exists (that is the no-freeze condition). The page bar is
      // the honest claim; page-1/page-2 boundaries already proved
      // the slicing. f002499 stays unmounted here by design.
      expect(find.text('f002499.txt'), findsNothing);
    },
  );

  testWidgets('T014 s2: prefix change resets pagination to page 1', (
    tester,
  ) async {
    final files = List<browse.FileEntryDto>.generate(
      230,
      (i) => _file('reports/r${i.toString().padLeft(4, '0')}.txt'),
    );
    final state = await _pumpPane(
      tester,
      rootListing: _listing('docs/', files: files),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Next page'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Files page 2 of 2'), findsOneWidget);

    // Drill somewhere else → the page counter restarts.
    state.nextListing = _listing('docs2/', folders: ['q1/'], files: files);
    await tester.tap(find.text('warehouse'));
    await tester.pumpAndSettle();

    expect(find.textContaining('Files page 1 of 2'), findsOneWidget);
    expect(find.byTooltip('Next page'), findsOneWidget);
  });

  testWidgets('T014 s2: file rows are single-line — name · size chip · date', (
    tester,
  ) async {
    await _pumpPane(
      tester,
      rootListing: _listing(
        'docs/',
        files: [_file('docs/report.pdf', size: BigInt.two.pow(20))],
      ),
    );
    await tester.pumpAndSettle();

    final tile = find.ancestor(
      of: find.text('report.pdf'),
      matching: find.byType(ListTile),
    );
    expect(tile, findsOneWidget);
    final widget = tester.widget<ListTile>(tile);
    expect(widget.subtitle, isNull, reason: 'single-line law: no subtitle');
    expect(
      find.descendant(of: tile, matching: find.text('1 MiB')),
      findsOneWidget,
    );
    // Date on the SAME line: the row carries the upload timestamp text.
    expect(
      find.descendant(
        of: tile,
        matching: find.text(BigInt.from(1733400000000).prettyTimestampMs()),
      ),
      findsOneWidget,
    );
    // One-page folders show no page bar at all.
    expect(find.textContaining('Files page'), findsNothing);
  });

  testWidgets(
    'T018 s3-UI: launcher starts the walk; progress ticks are the '
    'honesty bar',
    (tester) async {
      final (state, deep) = await _pumpEmptyResults(tester);
      // Pointer sentence (s2) plus the launcher it promises.
      expect(find.textContaining('deep search (T018 tier 3)'), findsOneWidget);
      await tester.tap(find.text('Deep search the whole bucket on B2'));
      await tester.pumpAndSettle();
      expect(deep.startCalls.single, ('b1', 'secrets'));
      expect(find.textContaining('Deep search running'), findsOneWidget);
      // The running walk hides the launcher — one walk at a time, in UI.
      expect(find.text('Deep search the whole bucket on B2'), findsNothing);
      // Two per-page ticks: counters are cumulative, matches accumulate
      // from each page's new hits (the Rust contract).
      deep.emit(
        BigInt.one,
        DeepSearchProgressD(
          pagesWalked: 1,
          objectsSeen: BigInt.from(1000),
          newHits: [_hit('docs/alpha.txt')],
        ),
      );
      await tester.pumpAndSettle();
      deep.emit(
        BigInt.one,
        DeepSearchProgressD(
          pagesWalked: 2,
          objectsSeen: BigInt.from(2000),
          newHits: [_hit('docs/beta.txt'), _hit('docs/gamma.txt')],
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.textContaining('page 2, 2000 names read, 3 matches so far'),
        findsOneWidget,
      );
      // A running walk never re-runs the tier-2 search.
      expect(state.searchCalls.length, 1);
    },
  );

  testWidgets(
    'T018 s3-UI: Stop asks; the service answer says nothing committed',
    (tester) async {
      final (state, deep) = await _pumpEmptyResults(tester);
      await tester.tap(find.text('Deep search the whole bucket on B2'));
      await tester.pumpAndSettle();
      deep.emit(
        BigInt.one,
        DeepSearchProgressD(
          pagesWalked: 2,
          objectsSeen: BigInt.from(2000),
          newHits: const [],
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Stop the walk'));
      await tester.pumpAndSettle();
      // The ask was carried; the phase did NOT flip locally — truth is
      // the service's Done event (cancel-as-truth, deep_search.rs).
      expect(deep.cancelCalls.single, BigInt.one);
      expect(find.textContaining('Deep search running'), findsOneWidget);
      deep.emit(
        BigInt.one,
        DeepSearchDoneD(
          completed: false,
          pagesWalked: 2,
          objectsSeen: BigInt.from(2000),
          hitsTruncated: false,
          pageCapped: false,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('Deep search cancelled at page 2'),
          findsOneWidget);
      expect(find.textContaining('Nothing was committed'), findsOneWidget);
      // A cancelled walk commits nothing — the tier-2 search is NOT
      // re-run (the cache is untouched, and the card says so).
      expect(state.searchCalls.length, 1);
      // Cancelled re-arms the launcher (the operator may try again).
      expect(find.text('Deep search the whole bucket on B2'), findsOneWidget);
    },
  );

  testWidgets(
    'T018 s3-UI: completion re-runs the cached search — the fresh card '
    'IS the deep result',
    (tester) async {
      final (state, deep) = await _pumpEmptyResults(tester);
      await tester.tap(find.text('Deep search the whole bucket on B2'));
      await tester.pumpAndSettle();
      // The walk just committed 6000 objects into the cache; the tier-2
      // search over it now answers with hits and a fresh stamp.
      state.nextSearch = _search(
        'secrets',
        hits: [_hit('vault/secrets.txt')],
        cacheAgeSecs: BigInt.zero,
      );
      deep.emit(
        BigInt.one,
        DeepSearchDoneD(
          completed: true,
          pagesWalked: 6,
          objectsSeen: BigInt.from(6000),
          hitsTruncated: false,
          pageCapped: false,
        ),
      );
      await tester.pumpAndSettle();
      expect(state.searchCalls, ['secrets', 'secrets']);
      expect(find.textContaining('Deep search finished'), findsOneWidget);
      expect(find.textContaining('6000 names read across 6 pages'),
          findsOneWidget);
      // Fresh card, fresh stamp, the deep-found row present.
      expect(find.textContaining('last listed 0s ago'), findsOneWidget);
      expect(find.text('secrets.txt'), findsOneWidget);
    },
  );

  testWidgets(
    'T018 s3-UI: declared caps are visible lines, never silence',
    (tester) async {
      final (state, deep) = await _pumpEmptyResults(tester);
      await tester.tap(find.text('Deep search the whole bucket on B2'));
      await tester.pumpAndSettle();
      state.nextSearch = _search(
        'secrets',
        hits: const [],
        cacheAgeSecs: null,
      );
      deep.emit(
        BigInt.one,
        DeepSearchDoneD(
          completed: true, // cap-truncated walks still complete
          pagesWalked: 1000,
          objectsSeen: BigInt.from(1000000),
          hitsTruncated: true,
          pageCapped: true,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('page ceiling'), findsOneWidget);
      expect(find.textContaining('match cap'), findsOneWidget);
      expect(find.textContaining('Deep search finished'), findsOneWidget);
      // Completion still re-runs the tier-2 search (the walk committed;
      // the canned answer keeps the SAME query — the card is for "secrets").
      expect(state.searchCalls, ['secrets', 'secrets']);
    },
  );

  testWidgets(
    'T018 s3-UI: failure names the message, commits nothing, re-arms',
    (tester) async {
      final (state, deep) = await _pumpEmptyResults(tester);
      await tester.tap(find.text('Deep search the whole bucket on B2'));
      await tester.pumpAndSettle();
      deep.emit(
        BigInt.one,
        DeepSearchFailedD(message: 'bucket vanished mid-walk'),
      );
      await tester.pumpAndSettle();
      expect(
        find.text('Deep search failed — bucket vanished mid-walk'),
        findsOneWidget,
      );
      expect(state.searchCalls.length, 1);
      expect(find.text('Deep search the whole bucket on B2'), findsOneWidget);
    },
  );

  testWidgets(
    'T018 s3-UI: a busy refusal reads as its sentence',
    (tester) async {
      final (state, deep) = await _pumpEmptyResults(tester);
      deep.nextRefusal = DeepSearchRefused(
        DeepSearchRefusedKind.bucketBusy,
        'a deep search is already running for this bucket',
      );
      await tester.tap(find.text('Deep search the whole bucket on B2'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('a deep search is already running'),
        findsOneWidget,
      );
      // No phase was entered, no job taken — the launcher stays armed.
      expect(find.text('Deep search the whole bucket on B2'), findsOneWidget);
      expect(deep.cancelCalls, isEmpty);
    },
  );

  testWidgets(
    'T018 s3-UI: closing the card stops the walk; the truth lands on the '
    'dead view without a zombie',
    (tester) async {
      final (state, deep) = await _pumpEmptyResults(tester);
      await tester.tap(find.text('Deep search the whole bucket on B2'));
      await tester.pumpAndSettle();
      deep.emit(
        BigInt.one,
        DeepSearchProgressD(
          pagesWalked: 1,
          objectsSeen: BigInt.from(1000),
          newHits: const [],
        ),
      );
      await tester.pumpAndSettle();
      // Close the card while the walk runs (the X in the query field).
      await tester.tap(find.byIcon(Icons.close));
      await tester.pumpAndSettle();
      expect(deep.cancelCalls.single, BigInt.one);
      // The card is gone; results view closed, folder view back.
      expect(find.textContaining('Deep search'), findsNothing);
      // The late terminal (the service's answer to the cancel) lands on
      // the dead subscription — no crash, no zombie UI.
      deep.emit(
        BigInt.one,
        DeepSearchDoneD(
          completed: false,
          pagesWalked: 1,
          objectsSeen: BigInt.from(1000),
          hitsTruncated: false,
          pageCapped: false,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('Deep search'), findsNothing);
    },
  );
}
