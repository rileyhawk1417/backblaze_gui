// T029 slice 3 — the planned directory-download confirm.
//
// The thing under test is the s3 law pack: the dialog plans from the
// injected rust-side preview, the per-child collision decision happens at
// enqueue time (skip = size AND sha1, a different-content file is always a
// NEW decision, save-as-new mints are display-only until the engine
// freezes them), per-child pre-answers never hash, the gate never writes
// the global card, remember-last fires only after a successful enqueue,
// and a gate cancel leaves zero engine jobs and zero local writes.

import 'dart:convert';
import 'dart:io';

import 'package:backblaze_gui/src/rust/api/transfer_surface.dart' as transfer;
import 'package:backblaze_gui/state/app_state.dart';
import 'package:backblaze_gui/widgets/download_dialogs.dart';
import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const kPreviewKeyPrefix = 'docs/';

class FakeDirState extends AppState {
  FakeDirState({this.seedDir}) {
    if (seedDir != null) downloadDir = seedDir;
  }

  final String? seedDir;
  bool enqueueSucceeds = true;
  final List<String> rememberedDirs = [];
  final List<
      ({
        String dir,
        String prefix,
        List<transfer.DirectoryChildDecisionDto> decisions,
      })> planned = [];

  @override
  Future<void> loadDownloadDir() async {
    // the real loader reads the settings DB; the fake keeps seedDir.
  }

  @override
  Future<void> setDownloadDir(String dir) async {
    rememberedDirs.add(dir);
    downloadDir = dir;
  }

  @override
  Future<transfer.EnqueuedDirectoryDownloadDto?>
      enqueueDownloadDirectoryPlanned({
    required String bucketId,
    required String keyPrefix,
    required String destinationDir,
    required List<transfer.DirectoryChildDecisionDto> decisions,
  }) async {
    if (!enqueueSucceeds) {
      engineError = 'engine refused the folder';
      return null;
    }
    final queued = decisions
        .where(
          (d) => d.action != transfer.DirectoryChildActionDto.skip,
        )
        .length;
    planned.add((dir: destinationDir, prefix: keyPrefix, decisions: decisions));
    return transfer.EnqueuedDirectoryDownloadDto(
      batchId: queued > 0 ? BigInt.one : null,
      queued: BigInt.from(queued),
      skipped: BigInt.from(decisions.length - queued),
    );
  }
}

/// A preview child from a (key, bytes, content) row — the sha1 must match
/// whatever a fixture would hash for the identical-skip law to bite.
transfer.DirectoryDownloadPreviewChildDto childOf(
  String key,
  int bytes,
  String sha1,
) =>
    transfer.DirectoryDownloadPreviewChildDto(
      originalKey: key,
      relPath: key.substring(kPreviewKeyPrefix.length),
      fileId: '4_file-${key.hashCode}',
      contentLength: BigInt.from(bytes),
      contentSha1: sha1,
    );

transfer.DirectoryDownloadPreviewDto previewOf(
  Iterable<transfer.DirectoryDownloadPreviewChildDto> children,
) =>
    transfer.DirectoryDownloadPreviewDto(children: children.toList());

String _sha1Of(String content) =>
    crypto.sha1.convert(utf8.encode(content)).toString();

Future<void> _pumpDialog(
  WidgetTester tester, {
  required FakeDirState state,
  required transfer.DirectoryDownloadPreviewDto preview,
  String folderName = 'docs',
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Builder(
          builder: (context) => ElevatedButton(
            onPressed: () => showDirectoryDownloadConfirm(
              context,
              state: state,
              bucketId: 'bid-1',
              bucketName: 'main-bucket',
              keyPrefix: kPreviewKeyPrefix,
              folderName: folderName,
              preview: preview,
            ),
            child: const Text('open'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

/// Seed a fixture file. Real I/O in a testWidgets body never completes
/// inside the FakeAsync zone — every disk step rides [tester.runAsync]
/// (the fake-async I/O law from T029 s2).
Future<void> _writeFixture(
  WidgetTester tester,
  String path,
  String content,
) =>
    tester.runAsync(() => File(path).writeAsString(content));

String _dialogText(WidgetTester tester) => tester
    .widgetList<Text>(
      find.descendant(of: find.byType(Dialog).last, matching: find.byType(Text)),
    )
    .map((t) => t.data ?? '')
    .join(' ');

void main() {
  late Directory workspace;
  setUp(() async {
    workspace = await Directory.systemTemp.createTemp('b2ui-dldir-test');
  });
  tearDown(() async {
    await workspace.delete(recursive: true);
  });

  testWidgets('plain enqueue: every child downloads, remember-last fires',
      (tester) async {
    final state = FakeDirState();
    final preview = previewOf([
      childOf('docs/a.txt', 12, _sha1Of('a-body')),
      childOf('docs/sub/b.txt', 34, _sha1Of('b-body')),
    ]);
    await _pumpDialog(tester, state: state, preview: preview);
    await tester.enterText(
      find.byType(TextField).first,
      workspace.path,
    );
    await tester.pump();
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();

    expect(state.planned, hasLength(1));
    expect(state.planned.single.dir, workspace.path);
    expect(state.planned.single.prefix, kPreviewKeyPrefix);
    expect(
      state.planned.single.decisions.map((d) => d.action),
      everyElement(transfer.DirectoryChildActionDto.download),
    );
    expect(state.rememberedDirs, [workspace.path]);
    // The dialog closed with the engine outcome — nothing left stacked.
    expect(find.byType(Dialog), findsNothing);
  });

  testWidgets('empty destination keeps Download disabled (test law: '
      'enterText before any tap)', (tester) async {
    final state = FakeDirState();
    final preview = previewOf([childOf('docs/a.txt', 12, _sha1Of('a'))]);
    await _pumpDialog(tester, state: state, preview: preview);
    final button = tester.widget<FilledButton>(
      find.ancestor(
        of: find.text('Download'),
        matching: find.byType(FilledButton),
      ),
    );
    expect(button.onPressed, isNull);
    expect(state.planned, isEmpty);
    expect(state.rememberedDirs, isEmpty);
  });

  testWidgets('empty preview: honest nothing-cached copy, Download '
      'disabled', (tester) async {
    final state = FakeDirState();
    await _pumpDialog(tester, state: state, preview: previewOf([]));
    expect(_dialogText(tester), contains('no files cached for this folder'));
    final button = tester.widget<FilledButton>(
      find.ancestor(
        of: find.text('Download'),
        matching: find.byType(FilledButton),
      ),
    );
    expect(button.onPressed, isNull);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
  });

  testWidgets('save-as-new gate: mint is display-only, nothing lands on '
      'disk until the engine writes', (tester) async {
    final state = FakeDirState();
    final preview = previewOf([childOf('docs/a.txt', 12, _sha1Of('remote'))]);
    await _writeFixture(tester, '${workspace.path}/a.txt', 'local-body');
    await _pumpDialog(tester, state: state, preview: preview);
    await tester.enterText(find.byType(TextField).first, workspace.path);
    await tester.pump();
    await tester.tap(find.text('Save as new'));
    await tester.pump();
    expect(_dialogText(tester), contains('saves as “a (1).txt”'));
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();

    expect(
      state.planned.single.decisions.single.action,
      transfer.DirectoryChildActionDto.saveAsNew,
    );
    // The dialog never writes: only the pre-existing fixture is on disk.
    expect(File('${workspace.path}/a (1).txt').existsSync(), isFalse);
    expect(File('${workspace.path}/a.txt').readAsStringSync(), 'local-body');
    expect(state.rememberedDirs, [workspace.path]);
  });

  testWidgets('skip-identical gate: size AND sha1 match → skip decision',
      (tester) async {
    final state = FakeDirState();
    const body = 'byte-for-byte';
    final preview = previewOf([
      childOf('docs/a.txt', body.length, _sha1Of(body)),
      childOf('docs/new.txt', 5, _sha1Of('other')),
    ]);
    await _writeFixture(tester, '${workspace.path}/a.txt', body);
    await _pumpDialog(tester, state: state, preview: preview);
    await tester.enterText(find.byType(TextField).first, workspace.path);
    await tester.pump();
    await tester.tap(find.text('Skip identical'));
    await tester.pump();
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();

    final decisions = state.planned.single.decisions;
    expect(
      decisions.firstWhere((d) => d.key == 'docs/a.txt').action,
      transfer.DirectoryChildActionDto.skip,
    );
    expect(
      decisions.firstWhere((d) => d.key == 'docs/new.txt').action,
      transfer.DirectoryChildActionDto.download,
    );
  });

  testWidgets('per-child pre-answer in ask gate: no hash, no question '
      'popup, the pre-answer rides the enqueue', (tester) async {
    final state = FakeDirState();
    final preview = previewOf([childOf('docs/a.txt', 12, _sha1Of('remote'))]);
    // Real local file with DIFFERENT content — a pre-answer must never
    // need the comparing overlay to justify itself.
    await _writeFixture(tester, '${workspace.path}/a.txt', 'local-other');
    await _pumpDialog(tester, state: state, preview: preview);
    await tester.enterText(find.byType(TextField).first, workspace.path);
    await tester.pump();
    await tester.tap(find.byWidgetPredicate(
      (w) => w is DropdownButton<dynamic>,
    ));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Skip it').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();

    expect(
      state.planned.single.decisions.single.action,
      transfer.DirectoryChildActionDto.skip,
    );
    // The local file is untouched by a skip.
    expect(File('${workspace.path}/a.txt').readAsStringSync(), 'local-other');
    expect(state.rememberedDirs, [workspace.path]);
  });

  testWidgets('ask gate + different content: the question dialog opens, '
      'save-as-new answer rides the enqueue', (tester) async {
    final state = FakeDirState();
    final preview = previewOf([childOf('docs/a.txt', 12, _sha1Of('remote'))]);
    await _writeFixture(tester, '${workspace.path}/a.txt', 'local-other');
    await _pumpDialog(tester, state: state, preview: preview);
    await tester.enterText(find.byType(TextField).first, workspace.path);
    await tester.pump();
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();

    // The per-child question names the exact target and what the compare
    // said; Cancel / Skip / Overwrite / Save-as-new answers.
    final questionText = _dialogText(tester);
    expect(questionText, contains('exists with different content'));
    expect(questionText, contains('a.txt'));
    expect(questionText, contains('a (1).txt'));
    await tester.tap(find.text('Save as “a (1).txt”'));
    await tester.pumpAndSettle();
    expect(
      state.planned.single.decisions.single.action,
      transfer.DirectoryChildActionDto.saveAsNew,
    );
  });

  testWidgets('question-dialog Cancel closes everything: zero enqueues, '
      'zero writes', (tester) async {
    final state = FakeDirState();
    final preview = previewOf([childOf('docs/a.txt', 12, _sha1Of('remote'))]);
    await _writeFixture(tester, '${workspace.path}/a.txt', 'local-other');
    await _pumpDialog(tester, state: state, preview: preview);
    await tester.enterText(find.byType(TextField).first, workspace.path);
    await tester.pump();
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();
    // Stacked dialogs: scope the Cancel to the top-most one (the finder
    // law from the s2 dialog family).
    await tester.tap(find.descendant(
      of: find.byType(Dialog).last,
      matching: find.text('Cancel'),
    ));
    await tester.pumpAndSettle();

    expect(state.planned, isEmpty);
    expect(state.rememberedDirs, isEmpty);
    expect(find.byType(Dialog), findsNothing);
  });

  testWidgets('overwrite gate: decided without hashing, no question',
      (tester) async {
    final state = FakeDirState();
    final preview = previewOf([
      childOf('docs/a.txt', 12, _sha1Of('remote')),
      childOf('docs/new.txt', 5, _sha1Of('other')),
    ]);
    await _writeFixture(tester, '${workspace.path}/a.txt', 'local-other');
    await _pumpDialog(tester, state: state, preview: preview);
    await tester.enterText(find.byType(TextField).first, workspace.path);
    await tester.pump();
    await tester.tap(find.text('Overwrite'));
    await tester.pump();
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();

    final actions =
        state.planned.single.decisions.map((d) => d.action).toSet();
    expect(actions,
        {transfer.DirectoryChildActionDto.overwrite,
         transfer.DirectoryChildActionDto.download});
    expect(state.rememberedDirs, [workspace.path]);
  });

  testWidgets('more than 50 children: the honesty line says they are '
      'decided by the gate too', (tester) async {
    final state = FakeDirState();
    final preview = previewOf([
      for (var i = 0; i < 52; i++)
        childOf('docs/f$i.txt', 1, _sha1Of('body-$i')),
    ]);
    await _pumpDialog(tester, state: state, preview: preview);
    await tester.enterText(find.byType(TextField).first, workspace.path);
    await tester.pump();
    expect(_dialogText(tester), contains('…and 2 more files'));
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();
    // All 52 were decided even though only 50 rows rendered.
    expect(state.planned.single.decisions, hasLength(52));
  });
}
