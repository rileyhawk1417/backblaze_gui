// T017 UI slice — offline widget tests for the shared version-history
// component family (concept A), wired to the live DTO shapes. The POC
// suite (version_history_poc_test.dart) stays as the behavioral template
// until the POC file is dropped.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:backblaze_gui/src/rust/api/versions_surface.dart' as versions;
import 'package:backblaze_gui/util/format.dart';
import 'package:backblaze_gui/widgets/version_history.dart';

final tsHead = BigInt.from(1700000100000);
final tsOlder = BigInt.from(1690000000000);
final tsDefault = BigInt.from(1700000000000);
final tsDup = BigInt.from(1699999900000);

versions.VersionRowDto _row({
  required String fileId,
  BigInt? uploaded,
  bool marker = false,
  String? sha,
  BigInt? bytes,
}) {
  return versions.VersionRowDto(
    fileId: fileId,
    key: 'notes/report.pdf',
    displayName: 'report.pdf',
    deleteMarker: marker,
    action: marker ? 'hide' : 'upload',
    contentLength: bytes ?? BigInt.from(2048),
    contentSha1: sha ?? 'sha-$fileId',
    contentType: 'application/pdf',
    uploadTimestamp: uploaded ?? tsDefault,
  );
}

versions.VersionListingDto _listing({
  List<versions.VersionRowDto>? rows,
  bool truncated = false,
}) {
  return versions.VersionListingDto(
    key: 'notes/report.pdf',
    rows: rows ?? [_row(fileId: 'v-head')],
    truncated: truncated,
    pagesWalked: 1,
  );
}

class _RecordingOps implements VersionHistoryOps {
  @override
  Future<bool> Function(String versionFileId) get onRestore => (fileId) async {
    restoredFileIds.add(fileId);
    return true;
  };

  @override
  Future<bool> Function() get onUnhide => () async {
    unhides++;
    return true;
  };

  @override
  Future<bool> Function() get onDeleteKeyPermanently => () async {
    deletes++;
    return true;
  };

  final List<String> restoredFileIds = [];
  int unhides = 0;
  int deletes = 0;
}

Widget _host({
  required versions.VersionListingDto? listing,
  required String? error,
  required _RecordingOps ops,
  bool showDialog_ = false,
}) {
  return MaterialApp(
    home: Builder(
      builder: (outerContext) => Scaffold(
        body: showDialog_
            ? Center(
                child: FilledButton(
                  onPressed: () => showDialog<void>(
                    context: outerContext,
                    builder: (_) => Dialog(
                      child: VersionHistoryContent(
                        listing: listing,
                        error: error,
                        historyKey: 'notes/report.pdf',
                        onReload: () {},
                        ops: ops,
                        dialogContext: outerContext,
                      ),
                    ),
                  ),
                  child: const Text('open'),
                ),
              )
            : VersionHistoryContent(
                listing: listing,
                error: error,
                historyKey: 'notes/report.pdf',
                onReload: () {},
                ops: ops,
              ),
      ),
    ),
  );
}

Future<void> _pumpContent(
  WidgetTester tester, {
  required versions.VersionListingDto? listing,
  String? error,
  required _RecordingOps ops,
  bool showDialog_ = false,
}) async {
  tester.view.physicalSize = const Size(1200, 2200);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    _host(listing: listing, error: error, ops: ops, showDialog_: showDialog_),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'renders live rows newest-first with the current pill on the head content',
    (tester) async {
      final ops = _RecordingOps();
      await _pumpContent(
        tester,
        listing: _listing(
          rows: [
            _row(fileId: 'v-head', uploaded: tsHead),
            _row(fileId: 'v-older', uploaded: tsOlder),
          ],
        ),
        ops: ops,
      );
      expect(find.text('Version history — notes/report.pdf'), findsOneWidget);
      expect(
        find.text('2 versions · newest first · 4 KiB stored'),
        findsOneWidget,
      );
      expect(find.text('current'), findsOneWidget);
      expect(find.text('hidden'), findsNothing);
      // Rows start collapsed — the expansion IS the concept-A interaction.
      expect(find.text('Restore this file version'), findsNothing);
      expect(find.text('Version details'), findsNothing);
      // Order: head's time sorts above the older row's (verbatim walk order).
      expect(
        tester.getTopLeft(find.text(tsHead.prettyTimestampMs())).dy,
        lessThan(tester.getTopLeft(find.text(tsOlder.prettyTimestampMs())).dy),
      );
    },
  );

  testWidgets(
    'row tap expands details; restore confirm carries the never-overrides language and captures the fileId',
    (tester) async {
      final ops = _RecordingOps();
      await _pumpContent(
        tester,
        listing: _listing(
          rows: [
            _row(fileId: 'v-head', uploaded: tsHead),
            _row(fileId: 'v-older', uploaded: tsOlder),
          ],
        ),
        ops: ops,
      );
      await tester.tap(find.text(tsOlder.prettyTimestampMs()));
      await tester.pump();
      expect(find.text('Version details'), findsOneWidget);
      expect(find.text('File id'), findsOneWidget);
      expect(find.text('v-older'), findsOneWidget);

      await tester.tap(find.text('Restore this file version'));
      await tester.pumpAndSettle();
      expect(find.textContaining('back in as a NEW version'), findsOneWidget);
      expect(find.textContaining('stays untouched'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Restore'));
      await tester.pumpAndSettle();
      expect(ops.restoredFileIds, ['v-older']);
      expect(find.textContaining('Restore queued'), findsOneWidget);
    },
  );

  testWidgets(
    'already-current content disables restore with the byte-identical note',
    (tester) async {
      final ops = _RecordingOps();
      await _pumpContent(
        tester,
        listing: _listing(
          rows: [
            _row(fileId: 'v-head', sha: 'sha-a', uploaded: tsHead),
            _row(fileId: 'v-dup', sha: 'sha-a', uploaded: tsDup),
          ],
        ),
        ops: ops,
      );
      await tester.tap(find.text(tsDup.prettyTimestampMs()));
      await tester.pump();
      expect(find.textContaining('byte-identical copy'), findsOneWidget);
      final button = tester.widget<FilledButton>(
        find.ancestor(
          of: find.text('Restore this file version'),
          matching: find.bySubtype<FilledButton>(),
        ),
      );
      expect(button.onPressed, isNull);
      await tester.tap(find.text('Restore this file version'));
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(ops.restoredFileIds, isEmpty);
    },
  );

  testWidgets(
    'delete-marker row renders honestly (strikethrough, hidden pill) and offers remove-marker; unhide captured',
    (tester) async {
      final ops = _RecordingOps();
      await _pumpContent(
        tester,
        listing: _listing(
          rows: [
            _row(fileId: 'v-marker', marker: true, uploaded: tsHead),
            _row(fileId: 'v-content', uploaded: tsOlder),
          ],
        ),
        ops: ops,
      );
      expect(find.text('hidden'), findsOneWidget);
      final markerTime = tsHead.prettyTimestampMs();
      final text = tester.widget<Text>(find.text(markerTime));
      expect(text.style?.decoration, TextDecoration.lineThrough);
      expect(find.text('current'), findsNothing); // name hidden right now

      await tester.tap(find.text(markerTime));
      await tester.pump();
      await tester.tap(find.text('Remove hide marker'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Removes the hide marker on this version'),
        findsOneWidget,
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Remove hide marker'));
      await tester.pumpAndSettle();
      expect(ops.unhides, 1);
    },
  );

  testWidgets('truncated walk surfaces the loud banner', (tester) async {
    final ops = _RecordingOps();
    await _pumpContent(
      tester,
      listing: _listing(
        truncated: true,
        rows: [
          _row(fileId: 'v-head'),
          _row(fileId: 'v-2'),
          _row(fileId: 'v-3'),
        ],
      ),
      ops: ops,
    );
    expect(find.textContaining('hit the page cap'), findsOneWidget);
    expect(find.textContaining('Older versions exist'), findsOneWidget);
  });

  testWidgets('walk error renders loud, never an empty stack', (tester) async {
    final ops = _RecordingOps();
    await _pumpContent(tester, listing: null, error: 'refused', ops: ops);
    expect(find.text('refused'), findsOneWidget);
    expect(find.text('Permanently delete all versions…'), findsNothing);
  });

  testWidgets(
    'permanent delete: step 1 names key+count+bytes, step 2 NO-undo, confirm pops the parent dialog and captures the delete',
    (tester) async {
      final ops = _RecordingOps();
      await _pumpContent(
        tester,
        listing: _listing(
          rows: [
            _row(fileId: 'v-marker', marker: true, uploaded: tsHead),
            _row(
              fileId: 'v-content',
              bytes: BigInt.from(1024) * BigInt.from(1024),
              uploaded: tsOlder,
            ),
          ],
        ),
        ops: ops,
        showDialog_: true,
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();

      await tester.tap(find.text('Permanently delete all versions…'));
      await tester.pumpAndSettle();
      expect(find.text('"notes/report.pdf"'), findsOneWidget);
      expect(
        find.textContaining('2 versions will be destroyed'),
        findsOneWidget,
      );
      expect(find.textContaining('Frees about 1 MiB'), findsOneWidget);
      expect(find.textContaining('1 hide marker row'), findsOneWidget);
      expect(
        find.text('Take a moment — this cannot be undone.'),
        findsOneWidget,
      );

      await tester.tap(find.text('Review and confirm'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('NO undo and NO copy survives'),
        findsOneWidget,
      );
      expect(find.text('Permanently delete 2 versions'), findsOneWidget);

      await tester.tap(find.text('Permanently delete 2 versions'));
      await tester.pumpAndSettle();
      expect(ops.deletes, 1);
      // The parent version-history dialog popped with the confirm.
      expect(find.text('Version history — notes/report.pdf'), findsNothing);
    },
  );

  testWidgets(
    'perm-delete footer shows the browsing-removes-nothing line and the header sums stored bytes',
    (tester) async {
      final ops = _RecordingOps();
      await _pumpContent(
        tester,
        listing: _listing(
          rows: [
            _row(fileId: 'v-a', bytes: BigInt.from(1536)),
            _row(
              fileId: 'v-b',
              bytes: BigInt.from(1024) * BigInt.from(1024),
              uploaded: tsOlder,
            ),
          ],
        ),
        ops: ops,
      );
      expect(find.textContaining('1 MiB stored'), findsOneWidget);
      expect(find.textContaining('browsing removes nothing'), findsOneWidget);
    },
  );
}
