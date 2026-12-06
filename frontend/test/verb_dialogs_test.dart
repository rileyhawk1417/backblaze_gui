import 'package:backblaze_gui/src/rust/api/browse_surface.dart' as browse;
import 'package:backblaze_gui/widgets/verb_dialogs.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

/// T016 4b — the copy/move/rename dialog family, offline: the bridge is
/// faked through a quiet-listing loader, no FFI. Under test are the locked
/// design laws: ONE informative dialog (sentences naming the file/folder),
/// copy WITHOUT the amber block ("nothing is modified at the source"),
/// move/rename WITH it (source-removal + honest-race footnote), the
/// collision card naming clashing files with auto-rename ("name (1).ext",
/// default ON, minting counts past already-present "(1)" files), the
/// destination composer (bucket › chips › typed segment), and the folder
/// variants (folder + count + per-child leaf renames).

browse.FolderListingDto _listing(
  String prefix, {
  List<String> folders = const [],
  List<browse.FileEntryDto> files = const [],
}) => browse.FolderListingDto(
  prefix: prefix,
  folders: folders,
  files: files,
  fromCache: false,
  truncated: false,
  pagesWalked: 1,
);

browse.FileEntryDto _file(String key) => browse.FileEntryDto(
  key: key,
  displayName: key.split('/').last,
  fileId: 'file4-$key',
  contentLength: BigInt.from(1234),
  contentSha1: 'digest-$key',
  contentType: 'application/pdf',
  uploadTimestamp: BigInt.from(1733400000000),
);

String _allText(WidgetTester tester) => tester
    .widgetList<Text>(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.byType(Text),
      ),
    )
    .map((t) => t.data ?? _rich(t.textSpan))
    .join('\n');

String _rich(InlineSpan? span) {
  final buffer = StringBuffer();
  void walk(InlineSpan s) {
    if (s is TextSpan) {
      buffer.write(s.text ?? '');
      for (final child in s.children ?? const <InlineSpan>[]) {
        walk(child);
      }
    }
  }

  walk(span ?? const TextSpan());
  return buffer.toString();
}

/// Text inside the collision card (the container holding the Switch).
String _cardText(WidgetTester tester) {
  final container = find.ancestor(
    of: find.byKey(const Key('verb-auto-rename')),
    matching: find.byWidgetPredicate((w) => w is Container),
  );
  if (container.evaluate().isEmpty) return '';
  return tester
      .widgetList<Text>(
        find.descendant(of: container.first, matching: find.byType(Text)),
      )
      .map((t) => t.data ?? _rich(t.textSpan))
      .join('\n');
}

/// Pumps the dialog; the loader answers any prefix — explicit map entries
/// override, everything else walks as an honest empty normalized listing.
Future<browse.FolderListingDto?> Function(String) _loader(
  Map<String, browse.FolderListingDto> byPrefix,
) =>
    (prefix) async => byPrefix[prefix] ?? _listing(prefix);

Future<void> _pumpDialog(
  WidgetTester tester, {
  required VerbDialogRequest request,
  required Map<String, browse.FolderListingDto> quietByPrefix,
  required void Function(VerbPlan?) onPopped,
  Future<void> Function(WidgetTester)? preWalk,
}) async {
  // Tall viewport: the dialog content must fit without clipping so row
  // controls (the auto-rename Switch) stay hit-testable at their centers.
  tester.view.physicalSize = const Size(1200, 2200);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Builder(
          builder: (context) => Center(
            child: FilledButton(
              onPressed: () async {
                final plan = await showVerbDialog(
                  context,
                  request,
                  loader: _loader(quietByPrefix),
                  bucketName: 'warehouse',
                );
                onPopped(plan);
              },
              child: const Text('open'),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
  if (preWalk != null) {
    await preWalk(tester);
    await tester.pumpAndSettle();
  }
}

void main() {
  testWidgets('move file: source-removal sentence, race footnote, '
      'collision card with auto-rename minting', (tester) async {
    VerbPlan? plan;
    await _pumpDialog(
      tester,
      request: VerbDialogRequest(
        kind: VerbKind.move,
        isFolder: false,
        sourcePrefix: 'photos/',
        sourceName: 'keynote-v2.pdf',
        sourceKey: 'photos/keynote-v2.pdf',
      ),
      quietByPrefix: {
        '': _listing('', folders: ['raw/']),
        'raw/': _listing('raw/', files: [_file('raw/keynote-v2.pdf')]),
      },
      preWalk: (d) => d.tap(find.byKey(const Key('dest-sub:raw'))),
      onPopped: (p) => plan = p,
    );

    expect(find.text('Move keynote-v2.pdf to raw/'), findsOneWidget);
    final body = _allText(tester);
    // The "what happens" line shows the MINTED destination leaf — the
    // dialog informs the rename that will actually happen.
    expect(
      body,
      contains(
        'keynote-v2.pdf is copied to raw/keynote-v2 (1).pdf, then the '
        'current version under photos/ is removed; older versions of the '
        'source name stay in its version list',
      ),
    );
    expect(body, contains('the move becomes an extra version there'));
    expect(
      find.text('A file with this name already exists at the destination:'),
      findsOneWidget,
    );
    expect(_cardText(tester), contains('Auto-rename to "keynote-v2 (1).pdf"'));

    await tester.tap(find.byKey(const Key('verb-confirm')));
    await tester.pumpAndSettle();
    expect(plan!.kind, VerbKind.move);
    expect(plan!.destPrefix, 'raw/');
    expect(plan!.destName, 'keynote-v2 (1).pdf');
    expect(plan!.collidedDestKeys, ['raw/keynote-v2.pdf']);
  });

  testWidgets('copy file: same dialog minus the amber block — the '
      'collision note stays and "nothing is modified at the source"', (
    tester,
  ) async {
    VerbPlan? plan;
    await _pumpDialog(
      tester,
      request: VerbDialogRequest(
        kind: VerbKind.copy,
        isFolder: false,
        sourcePrefix: '',
        sourceName: 'keynote-v2.pdf',
        sourceKey: 'keynote-v2.pdf',
      ),
      quietByPrefix: {
        '': _listing('', files: [_file('keynote-v2.pdf')]),
      },
      onPopped: (p) => plan = p,
    );

    final body = _allText(tester);
    expect(body, contains('A new version of keynote-v2.pdf is created at'));
    expect(body, contains('Nothing is modified at the source.'));
    expect(body, isNot(contains('then the current version under')));

    await tester.tap(find.byKey(const Key('verb-confirm')));
    await tester.pumpAndSettle();
    expect(plan!.destName, 'keynote-v2 (1).pdf');
  });

  testWidgets('auto-rename OFF keeps the name — landing just adds a version', (
    tester,
  ) async {
    VerbPlan? plan;
    await _pumpDialog(
      tester,
      request: VerbDialogRequest(
        kind: VerbKind.move,
        isFolder: false,
        sourcePrefix: '',
        sourceName: 'keynote-v2.pdf',
        sourceKey: 'keynote-v2.pdf',
      ),
      quietByPrefix: {
        '': _listing('', files: [_file('keynote-v2.pdf')]),
      },
      onPopped: (p) => plan = p,
    );
    expect(_cardText(tester), contains('Auto-rename to "keynote-v2 (1).pdf"'));
    await tester.tap(find.byKey(const Key('verb-auto-rename')));
    await tester.pumpAndSettle();
    expect(_cardText(tester), contains('Keep the same name'));
    await tester.tap(find.byKey(const Key('verb-confirm')));
    await tester.pumpAndSettle();
    expect(plan!.destName, 'keynote-v2.pdf');
  });

  testWidgets('mint counts past an already-present "(1)": a (2).txt', (
    tester,
  ) async {
    VerbPlan? plan;
    await _pumpDialog(
      tester,
      request: VerbDialogRequest(
        kind: VerbKind.copy,
        isFolder: false,
        sourcePrefix: '',
        sourceName: 'a.txt',
        sourceKey: 'a.txt',
      ),
      quietByPrefix: {
        '': _listing('', files: [_file('a.txt'), _file('a (1).txt')]),
      },
      onPopped: (p) => plan = p,
    );
    expect(_cardText(tester), contains('Auto-rename to "a (2).txt"'));
    await tester.tap(find.byKey(const Key('verb-confirm')));
    await tester.pumpAndSettle();
    expect(plan!.destName, 'a (2).txt');
  });

  testWidgets('rename file: destination prefilled, name field prefilled, '
      'old-name history sentence', (tester) async {
    VerbPlan? plan;
    await _pumpDialog(
      tester,
      request: VerbDialogRequest(
        kind: VerbKind.rename,
        isFolder: false,
        sourcePrefix: 'photos/',
        sourceName: 'keynote-v2.pdf',
        sourceKey: 'photos/keynote-v2.pdf',
      ),
      quietByPrefix: {
        '': _listing('', folders: ['photos/']),
        'photos/': _listing('photos/'),
      },
      preWalk: (d) => d.tap(find.byKey(const Key('dest-sub:photos'))),
      onPopped: (p) => plan = p,
    );
    expect(find.text('Rename keynote-v2.pdf'), findsOneWidget);
    final field = tester
        .widget<TextField>(find.byKey(const Key('verb-dest-name')))
        .controller!;
    expect(field.text, 'keynote-v2.pdf');
    expect(
      _allText(tester),
      contains('the old name keeps its version history'),
    );

    await tester.enterText(find.byKey(const Key('verb-dest-name')), 'deck.pdf');
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('verb-confirm')));
    await tester.pumpAndSettle();
    expect(plan!.destName, 'deck.pdf');
    expect(plan!.destPrefix, 'photos/');
  });

  testWidgets('destination navigation: subfolder chips walk, crumbs '
      'truncate; the plan carries the walked prefix', (tester) async {
    VerbPlan? plan;
    await _pumpDialog(
      tester,
      request: VerbDialogRequest(
        kind: VerbKind.copy,
        isFolder: false,
        sourcePrefix: '',
        sourceName: 'a.txt',
        sourceKey: 'a.txt',
      ),
      quietByPrefix: {
        '': _listing('', folders: ['raw/']),
        'raw/': _listing('raw/', folders: ['deep/']),
      },
      onPopped: (p) => plan = p,
    );
    await tester.tap(find.byKey(const Key('dest-sub:raw')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('dest-sub:deep')));
    await tester.pumpAndSettle();
    expect(find.text('Copy a.txt to raw/deep/'), findsOneWidget);
    // Crumb taps truncate back down.
    await tester.tap(find.byKey(const Key('dest-crumb:0')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('verb-confirm')));
    await tester.pumpAndSettle();
    expect(plan!.destPrefix, 'raw/');
  });

  testWidgets('folder move: title carries folder + count, plan carries the '
      'target name, renames mint per clashed child', (tester) async {
    VerbPlan? plan;
    await _pumpDialog(
      tester,
      request: VerbDialogRequest(
        kind: VerbKind.move,
        isFolder: true,
        sourcePrefix: 'assets/',
        sourceName: 'assets',
        subtreeKeys: ['assets/a.txt', 'assets/sub/b.txt', 'assets/keep.txt'],
      ),
      quietByPrefix: {
        '': _listing('', folders: ['raw/']),
        // Folder keeps its name: the clash target is raw/assets/a.txt.
        'raw/': _listing('raw/', files: [_file('raw/assets/a.txt')]),
      },
      preWalk: (d) => d.tap(find.byKey(const Key('dest-sub:raw'))),
      onPopped: (p) => plan = p,
    );
    expect(find.text('Move assets/ to raw/'), findsOneWidget);
    expect(_allText(tester), contains('Move assets/ (3 files) to'));
    await tester.tap(find.byKey(const Key('verb-confirm')));
    await tester.pumpAndSettle();
    expect(plan!.isFolder, isTrue);
    expect(plan!.destPrefix, 'raw/');
    expect(plan!.destName, 'assets');
    expect(plan!.renames, {'a.txt': 'a (1).txt'});
    expect(plan!.collidedDestKeys, ['raw/assets/a.txt']);
  });

  testWidgets('folder copy keeps the source untouched; empty subtree keeps '
      'confirm disabled', (tester) async {
    VerbPlan? plan;
    await _pumpDialog(
      tester,
      request: VerbDialogRequest(
        kind: VerbKind.copy,
        isFolder: true,
        sourcePrefix: 'empty/',
        sourceName: 'empty',
        subtreeKeys: [],
      ),
      quietByPrefix: {},
      onPopped: (p) => plan = p,
    );
    expect(_allText(tester), contains('the source folder is untouched'));
    final confirm = tester.widget<FilledButton>(
      find.byKey(const Key('verb-confirm')),
    );
    expect(
      confirm.onPressed,
      isNull,
      reason:
          'nothing cached under the folder — a doomed fan-out never '
          'launches',
    );
    expect(
      find.textContaining('Nothing is cached under empty/'),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const Key('verb-confirm')));
    await tester.pumpAndSettle();
    expect(plan, isNull, reason: 'confirm never fired');
  });
}
