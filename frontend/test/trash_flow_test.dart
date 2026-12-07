import 'package:backblaze_gui/pages/connection_page.dart';
import 'package:backblaze_gui/pages/trash_page.dart';
import 'package:backblaze_gui/src/rust/api/app_surface.dart';
import 'package:backblaze_gui/src/rust/api/trash_surface.dart' as trashlib;
import 'package:backblaze_gui/state/app_state.dart';
import 'package:backblaze_gui/util/format.dart';
import 'package:backblaze_gui/widgets/verb_dialogs.dart';
import 'package:backblaze_gui/widgets/verb_menu.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

/// T028 slice 4 — the recycle-bin UI, offline: the bridge is faked through
/// AppState overrides, no FFI. Under test are the locked laws: the
/// delete-verb swap on the row menu ("Move to trash…" default when the
/// observed rule is on), the two-step typed confirms naming exactly what
/// dies, the honest ≈ purge dates (never bare), the truncation caption
/// that keeps Empty disabled, and the Connection-page recycle toggle that
/// disables loud to the web console when the key can't write buckets.

trashlib.TrashItemDto _item(
  String key, {
  BigInt? bytes,
  bool hidden = false,
  int copies = 2,
}) => trashlib.TrashItemDto(
  originalKey: key,
  headFileId: 'trashfile4-$key',
  headBytes: bytes ?? BigInt.from(1024 * 1024),
  headSha1: 'deadbeef$key',
  headUploadTimestampMs: BigInt.from(1765000000000),
  hidden: hidden,
  rowCount: copies,
);

/// Fakes for the slice-4 surface: every trash verb routes through
/// AppState so the real call sites are the thing under test.
class FakeTrashState extends AppState {
  FakeTrashState({
    this.testRecycleDays,
    this.seedItems = const [],
    this.seedTruncated = false,
    List<BucketDto> testBuckets = const [],
  }) {
    buckets = testBuckets;
    profile = testBuckets.isEmpty
        ? null
        : ConnectionProfileDto(
            accountId: 'acc-1',
            apiUrl: 'https://api.example.test',
            s3ApiUrl: 'https://s3.example.test',
            downloadUrl: 'https://dl.example.test',
            allowedCapabilities: const ['listBuckets', 'listFiles'],
            allowedBucketIds: const ['bid-1'],
          );
  }

  final int? testRecycleDays;
  final List<trashlib.TrashItemDto> seedItems;
  final bool seedTruncated;

  final List<String> walked = [];
  final List<String> trashed = [];
  final List<String> trashedPermanently = [];
  final List<String> restored = [];
  final List<String> emptied = [];
  final List<(String, bool)> recycleFlips = [];

  // The page mounts a post-frame usage refresh; tests answer with an
  // empty ledger instead of touching the real db bridge.
  @override
  Future<void> refreshUsage() async {
    usageLoaded = true;
  }

  @override
  bool get trashTruncated => seedTruncated;

  @override
  List<trashlib.TrashItemDto> get trashItems => seedItems;

  /// The observed rule, offline: the test's pinned answer.
  @override
  int? recycleDaysOf(String bucketId) => testRecycleDays;

  @override
  Future<void> loadTrash({required String bucketId}) async {
    walked.add(bucketId);
  }

  @override
  Future<bool> deleteKeyToTrash({
    required String bucketId,
    required String key,
  }) async {
    trashed.add(key);
    return true;
  }

  @override
  Future<bool> deleteKeyPermanently({
    required String bucketId,
    required String key,
  }) async {
    trashedPermanently.add(key);
    return true;
  }

  @override
  Future<bool> restoreFromTrash({
    required String bucketId,
    required String trashKey,
    required String trashFileId,
  }) async {
    restored.add(trashKey);
    return true;
  }

  @override
  Future<bool> emptyTrash({required String bucketId}) async {
    emptied.add(bucketId);
    return true;
  }

  @override
  Future<bool> setRecycle({
    required String bucketId,
    required bool enabled,
  }) async {
    recycleFlips.add((bucketId, enabled));
    return true;
  }
}

String _dialogText(WidgetTester tester) => tester
    .widgetList<Text>(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.byType(Text),
      ),
    )
    .map((t) => t.data ?? '')
    .join('\n');

Future<void> _pumpPage(WidgetTester tester, FakeTrashState state) async {
  tester.view.physicalSize = const Size(1080, 2400);
  tester.view.devicePixelRatio = 2.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: AppStateScope(notifier: state, child: const TrashPage()),
      ),
    ),
  );
  await tester.pump();
}

void main() {
  testWidgets('row menu swap: rule on → "Move to trash…" is the default '
      'delete verb and permanent delete stays as the second', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => ElevatedButton(
              onPressed: () async {
                await showRowVerbMenu(context, Offset.zero, recycleOn: true);
              },
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Move to trash…'), findsOneWidget);
    expect(find.text('Permanently delete…'), findsOneWidget);
    expect(find.text('Version history…'), findsOneWidget);
  });

  testWidgets('row menu without the rule: the verb set stays the T017 set '
      '(no trash verb appears)', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => ElevatedButton(
              onPressed: () async {
                await showRowVerbMenu(context, Offset.zero);
              },
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Move to trash…'), findsNothing);
    expect(find.text('Permanently delete…'), findsOneWidget);
  });

  testWidgets('move-to-trash: step 1 names the trade-offs, step 2 demands '
      'the typed key, wrong words keep the button dead, the exact key '
      'fires the TrashMove enqueue', (tester) async {
    String? sentKey;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => ElevatedButton(
              onPressed: () async {
                await showMoveToTrashConfirm(
                  context,
                  key: 'docs/a.txt',
                  bytes: BigInt.from(2048),
                  purgeAt: DateTime(2026, 12, 15),
                  onConfirm: () => sentKey = 'docs/a.txt',
                );
              },
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    final text = _dialogText(tester);
    expect(text, contains('trash/docs/a.txt'));
    expect(text, contains('Storage doubles while the copy is parked'));
    expect(text, contains('Dec 15'));
    expect(text, contains('≈'));
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    // Step 2: typed word law — button dead until the exact key.
    final confirm = find.widgetWithText(FilledButton, 'Confirm');
    expect(tester.widget<FilledButton>(confirm).onPressed, isNull);
    await tester.enterText(find.byType(TextField), 'docs/b.txt');
    await tester.pump();
    expect(tester.widget<FilledButton>(confirm).onPressed, isNull);
    await tester.enterText(find.byType(TextField), 'docs/a.txt');
    await tester.pump();
    expect(tester.widget<FilledButton>(confirm).onPressed, isNotNull);
    await tester.tap(confirm);
    await tester.pumpAndSettle();
    expect(sentKey, 'docs/a.txt');
  });

  testWidgets('empty-trash: step 1 counts honestly, step 2 demands the '
      'typed bucket name', (tester) async {
    String? emptied;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => ElevatedButton(
              onPressed: () async {
                await showEmptyTrashConfirm(
                  context,
                  bucketName: 'main-bucket',
                  bucketId: 'bid-1',
                  count: 3,
                  bytes: BigInt.from(5 * 1024 * 1024),
                  onConfirm: () => emptied = 'bid-1',
                );
              },
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(_dialogText(tester), contains('3 items, freeing about 5 MiB'));
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    final confirm = find.widgetWithText(FilledButton, 'Confirm');
    expect(tester.widget<FilledButton>(confirm).onPressed, isNull);
    await tester.enterText(find.byType(TextField), 'other-bucket');
    await tester.pump();
    expect(tester.widget<FilledButton>(confirm).onPressed, isNull);
    await tester.enterText(find.byType(TextField), 'main-bucket');
    await tester.pump();
    await tester.tap(confirm);
    await tester.pumpAndSettle();
    expect(emptied, 'bid-1');
  });

  testWidgets('restore: single informative step, no typed gate, confirms '
      'the copy stays parked', (tester) async {
    bool done = false;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => ElevatedButton(
              onPressed: () async {
                await showRestoreTrashConfirm(
                  context,
                  originalKey: 'docs/a.txt',
                  onConfirm: () => done = true,
                );
              },
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    final text = _dialogText(tester);
    expect(text, contains('nothing older is ever dropped'));
    expect(text, contains('restoring never deletes'));
    expect(find.byType(TextField), findsNothing);
    await tester.tap(find.text('Restore'));
    await tester.pumpAndSettle();
    expect(done, isTrue);
  });

  testWidgets('trash page: rows name the honest metadata, the walk is '
      'live, refresh exists', (tester) async {
    final state = FakeTrashState(
      seedItems: [
        _item('docs/a.txt'),
        _item('hidden-marker.bin', hidden: true),
      ],
      testBuckets: const [
        BucketDto(
          bucketId: 'bid-1',
          bucketName: 'main-bucket',
          bucketType: 'allPrivate',
          recycleDays: 8,
          canWriteBuckets: true,
        ),
      ],
    );
    await _pumpPage(tester, state);
    expect(find.text('docs/a.txt'), findsOneWidget);
    expect(find.text('hidden-marker.bin'), findsOneWidget);
    expect(find.textContaining('hidden marker'), findsOneWidget);
    expect(find.textContaining('purges ≈'), findsNWidgets(2));
    expect(find.textContaining('2 copies'), findsWidgets);
    expect(find.text('Empty trash…'), findsOneWidget);
    expect(state.walked, ['bid-1']);
    await tester.tap(find.byTooltip('Re-walk the trash'));
    await tester.pump();
    expect(state.walked, ['bid-1', 'bid-1']);
  });

  testWidgets('trash page truncation: Empty disables with the honest '
      'caption (a half-seen trash never empties)', (tester) async {
    final state = FakeTrashState(
      seedTruncated: true,
      seedItems: [_item('docs/a.txt')],
    );
    await _pumpPage(tester, state);
    // FilledButton.icon's runtime type is the private WithIcon subclass —
    // match by predicate, not byType.
    final empty = find.ancestor(
      of: find.text('Empty trash…'),
      matching: find.byWidgetPredicate((w) => w is FilledButton),
    );
    expect(tester.widget<FilledButton>(empty.first).onPressed, isNull);
    expect(find.textContaining('First 1 shown'), findsOneWidget);
    expect(find.textContaining('the walk hit its page cap'), findsOneWidget);
  });

  testWidgets('empty trash routes the typed confirm into the enqueue verb', (
    tester,
  ) async {
    final state = FakeTrashState(
      seedItems: [_item('a'), _item('b')],
      testBuckets: const [
        BucketDto(
          bucketId: 'bid-1',
          bucketName: 'main-bucket',
          bucketType: 'allPrivate',
          recycleDays: null,
          canWriteBuckets: true,
        ),
      ],
    );
    await _pumpPage(tester, state);
    await tester.tap(find.text('Empty trash…'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    // The page resolves the picker's bucket name for the dialog.
    await tester.enterText(find.byType(TextField), 'main-bucket');
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Confirm'));
    await tester.pumpAndSettle();
    expect(state.emptied, ['bid-1']);
  });

  test('purge date: the ≈ window rides the trashed timestamp (+8 days)', () {
    final ts = BigInt.from(DateTime(2026, 12, 8).millisecondsSinceEpoch);
    expect(trashPurgeDate(ts), 'Dec 16');
  });

  test('parked bytes format rides the shared KiB/MiB law', () {
    expect(BigInt.from(1024 * 1024).prettyBytes(), '1 MiB');
  });

  testWidgets('connection page: rule-on bucket shows the ON sentence and a '
      'live switch; a flip routes the observed-truth refresh', (tester) async {
    final state = FakeTrashState(
      testRecycleDays: 8,
      testBuckets: const [
        BucketDto(
          bucketId: 'bid-1',
          bucketName: 'main-bucket',
          bucketType: 'allPrivate',
          recycleDays: 8,
          canWriteBuckets: true,
        ),
      ],
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: AppStateScope(notifier: state, child: const ConnectionPage()),
        ),
      ),
    );
    await tester.pump();
    expect(find.textContaining('recycleDays'), findsNothing);
    expect(find.textContaining('ON — trash copies park'), findsOneWidget);
    await tester.tap(find.widgetWithText(SwitchListTile, 'main-bucket'));
    await tester.pump();
    expect(state.recycleFlips, [('bid-1', false)]);
  });

  testWidgets('connection page without writeBuckets: the switch disables, '
      'the sentence names the web console — never pretend', (tester) async {
    final state = FakeTrashState(
      testBuckets: const [
        BucketDto(
          bucketId: 'bid-1',
          bucketName: 'read-only-bucket',
          bucketType: 'allPrivate',
          recycleDays: null,
          canWriteBuckets: false,
        ),
      ],
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: AppStateScope(notifier: state, child: const ConnectionPage()),
        ),
      ),
    );
    await tester.pump();
    expect(find.textContaining('managed in the web console'), findsOneWidget);
    expect(
      tester
          .widget<SwitchListTile>(
            find.widgetWithText(SwitchListTile, 'read-only-bucket'),
          )
          .onChanged,
      isNull,
    );
  });
}
