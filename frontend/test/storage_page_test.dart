import 'package:backblaze_gui/pages/storage_page.dart';
import 'package:backblaze_gui/src/rust/api/app_surface.dart';
import 'package:backblaze_gui/src/rust/api/browse_surface.dart' as browse;
import 'package:backblaze_gui/state/app_state.dart';
import 'package:flutter/material.dart';

import 'package:flutter_test/flutter_test.dart';

/// T016 UI slice 4a — the Storage page drill-down + the floating row verb
/// Popover, offline only: the bridge is faked through the openFolder
/// override (the browseLoader seam), no FFI, no keyring. Navigation,
/// truncation honesty, and the popover law (row keeps its size; menu
/// floats; verbs sit disabled until 4b) are the things under test.
BucketDto _bucket(String id, String name) =>
    BucketDto(bucketId: id, bucketName: name, bucketType: 'allPrivate');

browse.FileEntryDto _file(
  String key, {
  BigInt? size,
  String type = 'application/pdf',
}) =>
    browse.FileEntryDto(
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
}) =>
    browse.FolderListingDto(
      prefix: prefix,
      folders: folders,
      files: files,
      fromCache: false,
      truncated: truncated,
      pagesWalked: 2,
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
        body: AppStateScope(notifier: state, child: FilesPane(state: state)),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return state;
}

void main() {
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
      rootListing: _listing('', files: [_file('readme-1.txt')], truncated: true),
    );
    expect(find.textContaining('truncated prefix of the real one'), findsOneWidget);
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

    // The four verbs render in the floating menu; the row rect is the
    // SAME rect as before the menu opened (popover law).
    expect(find.text('Copy…'), findsOneWidget);
    expect(find.text('Move…'), findsOneWidget);
    expect(find.text('Rename…'), findsOneWidget);
    expect(find.text('Permanently delete…'), findsOneWidget);
    final rowDuring = tester.getRect(find.text('keynote-v2.pdf'));
    expect(rowDuring, rowBefore);

    // Permanently delete is still the disabled verb: tapping it leaves
    // the menu open (an ENABLED item would pop it).
    await tester.tap(find.text('Permanently delete…'), warnIfMissed: false);
    await tester.pumpAndSettle();
    expect(find.text('Permanently delete…'), findsOneWidget,
        reason: 'a disabled verb never closes the menu');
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
    expect(find.text('Copy keynote-v2.pdf to '), findsOneWidget,
        reason: 'the informative dialog, not an immediate enqueue');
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
    expect(state.copyCalls.single,
        ('keynote-v2.pdf', 'raw/keynote-v2.pdf'));
    expect(state.engineError, isNull);

    // Outside tap closes the menu; the row is still there afterwards.
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(find.text('Copy…'), findsNothing);
    expect(find.text('keynote-v2.pdf'), findsOneWidget);
  });

  testWidgets('folder rows carry the same Popover trigger', (tester) async {
    await _pumpPane(tester, rootListing: _listing('', folders: ['assets/']));
    await tester.tap(find.byKey(const ValueKey('kebab:folder:assets/')));
    await tester.pumpAndSettle();
    expect(find.text('Copy…'), findsOneWidget);
  });
}
