// T029 slice 2 — the single-file download confirm + enqueue-time gate.
//
// The thing under test is the LAW PACK: ask-at-enqueue (never mid-flight),
// skip-identical = size AND sha1 every size (local side hashed), a
// same-name different file is always a NEW question, overwrite names the
// exact replaced file, save-as-new mints the next free name as the job's
// display name, the override never writes the global card, remember-last
// happens only after a successful enqueue, and cancel leaves zero jobs.

import 'dart:io';

import 'package:backblaze_gui/src/rust/api/app_surface.dart' as browse;
import 'package:backblaze_gui/state/app_state.dart';
import 'package:backblaze_gui/widgets/download_dialogs.dart';
import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const kBucket = browse.BucketDto(
  bucketId: 'bid-1',
  bucketName: 'main-bucket',
  bucketType: 'allPrivate',
  canWriteBuckets: true,
);

class FakeDownloadState extends AppState {
  FakeDownloadState({this.seedDir}) {
    buckets = const [kBucket];
    if (seedDir != null) downloadDir = seedDir;
  }

  final String? seedDir;

  final List<({String fileName, String? destination, String sha1})> enqueued =
      [];
  final List<String> rememberedDirs = [];
  bool enqueueSucceeds = true;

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
  Future<BigInt?> enqueueDownload({
    required String bucketId,
    required String fileId,
    required String fileName,
    required String expectedSha1,
    String? destination,
  }) async {
    if (!enqueueSucceeds) {
      engineError = 'engine refused the download';
      return null;
    }
    enqueued.add((
      fileName: fileName,
      destination: destination,
      sha1: expectedSha1,
    ));
    return BigInt.one;
  }
}

Future<void> _pumpDialog(
  WidgetTester tester, {
  required FakeDownloadState state,
  required String fileName,
  required String expectedSha1,
  BigInt? bytes,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Builder(
          builder: (context) => ElevatedButton(
            onPressed: () => showDownloadConfirm(
              context,
              state: state,
              bucketId: kBucket.bucketId,
              bucketName: kBucket.bucketName,
              remoteKey: 'docs/$fileName',
              fileId: 'file-1',
              fileName: fileName,
              bytes: bytes ?? BigInt.from(4),
              expectedSha1: expectedSha1,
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
/// inside the FakeAsync zone — every disk step rides [tester.runAsync].
Future<void> _writeFixture(
  WidgetTester tester,
  String path,
  String content,
) => tester.runAsync(() => File(path).writeAsString(content));

/// Real disk paths inside the gate escape the fake-async zone via runAsync
/// (fixture writes too). Hashing itself is sync below the overlay threshold,
/// so it needs no help.
Future<void> _letIoThrough(WidgetTester tester) async {
  await tester.runAsync(() async {
    await Future<void>.delayed(const Duration(milliseconds: 100));
  });
  await tester.pump(const Duration(milliseconds: 100));
  await tester.pumpAndSettle();
}

String _dialogText(WidgetTester tester) => tester
    .widgetList<Text>(
      find.descendant(of: find.byType(Dialog), matching: find.byType(Text)),
    )
    .map((t) => t.data ?? '')
    .join(' ');

void main() {
  late Directory workspace; // the fake destination for every test
  setUp(() async {
    workspace = await Directory.systemTemp.createTemp('b2ui-dl-test');
  });
  tearDown(() async {
    await workspace.delete(recursive: true);
  });

  testWidgets('plain enqueue: destination + sha1 ride the job, '
      'remember-last fires only after success', (tester) async {
    final state = FakeDownloadState();
    await _pumpDialog(
      tester,
      state: state,
      fileName: 'a.txt',
      expectedSha1: 'd' * 40,
    );
    await tester.enterText(find.byType(TextField), workspace.path);
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Download'));
    await tester.pumpAndSettle();

    expect(state.enqueued, hasLength(1));
    expect(
      state.enqueued.single.destination,
      joinPath(workspace.path, 'a.txt'),
    );
    expect(state.enqueued.single.fileName, 'a.txt');
    expect(state.enqueued.single.sha1, 'd' * 40);
    expect(state.rememberedDirs, [workspace.path]);
    expect(find.text('Download “a.txt”'), findsNothing);
  });

  testWidgets('remembered destination prefills the field (remember-last, '
      'confirmed policy)', (tester) async {
    final state = FakeDownloadState(seedDir: workspace.path);
    await _pumpDialog(
      tester,
      state: state,
      fileName: 'a.txt',
      expectedSha1: 'd' * 40,
    );
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller!.text,
      workspace.path,
    );
    // one tap, no typing — then the job carries the prefill
    await tester.tap(find.widgetWithText(FilledButton, 'Download'));
    await tester.pumpAndSettle();
    expect(
      state.enqueued.single.destination,
      joinPath(workspace.path, 'a.txt'),
    );
  });

  testWidgets('skip-identical + byte-identical copy present → '
      '“you already have this file”, zero enqueues, zero writes', (
    tester,
  ) async {
    final content = 'local-copy-bytes';
    final local = File(joinPath(workspace.path, 'a.txt'));
    await _writeFixture(tester, local.path, content);
    final sha1 = crypto.sha1.convert(content.codeUnits).toString();
    final state = FakeDownloadState(seedDir: workspace.path);
    await _pumpDialog(
      tester,
      state: state,
      fileName: 'a.txt',
      expectedSha1: sha1,
      bytes: BigInt.from(content.length),
    );
    // flip the override to Skip identical, then go
    await tester.tap(find.text('Skip identical'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Download'));
    await _letIoThrough(tester);

    expect(state.enqueued, isEmpty);
    expect(_dialogText(tester), contains('already here, byte-identical'));
    expect(_dialogText(tester), contains('Nothing was downloaded'));
    await tester.tap(find.widgetWithText(FilledButton, 'OK'));
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
  });

  testWidgets('skip-identical + same-name different content → the NEW '
      'question saves-as-new and names the minted file (never auto-skips)', (
    tester,
  ) async {
    await _writeFixture(
      tester,
      joinPath(workspace.path, 'a.txt'),
      'different-content',
    );
    final state = FakeDownloadState(seedDir: workspace.path);
    await _pumpDialog(
      tester,
      state: state,
      fileName: 'a.txt',
      expectedSha1: 'd' * 40,
    );
    await tester.tap(find.text('Skip identical'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Download'));
    await _letIoThrough(tester);

    expect(_dialogText(tester), contains('exists with different content'));
    expect(_dialogText(tester), contains('content hash differs'));
    await tester.tap(find.widgetWithText(FilledButton, 'Save as “a (1).txt”'));
    await tester.pumpAndSettle();
    expect(state.enqueued.single.fileName, 'a (1).txt');
    expect(
      state.enqueued.single.destination,
      joinPath(workspace.path, 'a (1).txt'),
    );
  });

  testWidgets('ask mode + existing same-name file → the decision dialog; '
      'overwrite names the replacement (the exact file it replaces)', (
    tester,
  ) async {
    await _writeFixture(tester, joinPath(workspace.path, 'a.txt'), 'old');
    final state = FakeDownloadState(seedDir: workspace.path);
    await _pumpDialog(
      tester,
      state: state,
      fileName: 'a.txt',
      expectedSha1: 'd' * 40,
    );
    await tester.tap(find.widgetWithText(FilledButton, 'Download'));
    await _letIoThrough(tester);

    expect(_dialogText(tester), contains('already exists here'));
    await tester.tap(find.text('Overwrite it'));
    await tester.pumpAndSettle();
    expect(state.enqueued.single.fileName, 'a.txt');
    expect(
      state.enqueued.single.destination,
      joinPath(workspace.path, 'a.txt'),
    );
  });

  testWidgets('save-as-new override on an existing name → mints directly, '
      'no question, no hashing, minted name IS the job name', (tester) async {
    await _writeFixture(tester, joinPath(workspace.path, 'a.txt'), 'old');
    final state = FakeDownloadState(seedDir: workspace.path);
    await _pumpDialog(
      tester,
      state: state,
      fileName: 'a.txt',
      expectedSha1: 'd' * 40,
    );
    await tester.tap(find.text('Save as new'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Download'));
    await tester.pumpAndSettle();
    expect(state.enqueued.single.fileName, 'a (1).txt');
    expect(find.byType(Dialog), findsNothing);
  });

  testWidgets('cancel at the collision question → zero enqueues, zero local '
      'writes, dialog closes', (tester) async {
    await _writeFixture(tester, joinPath(workspace.path, 'a.txt'), 'old');
    final state = FakeDownloadState(seedDir: workspace.path);
    await _pumpDialog(
      tester,
      state: state,
      fileName: 'a.txt',
      expectedSha1: 'd' * 40,
    );
    await tester.tap(find.widgetWithText(FilledButton, 'Download'));
    await _letIoThrough(tester);
    // Two dialogs are stacked now — cancel the QUESTION (topmost), not the
    // confirm beneath it.
    await tester.tap(find.descendant(
      of: find.byType(Dialog).last,
      matching: find.text('Cancel'),
    ));
    await tester.pumpAndSettle();
    expect(state.enqueued, isEmpty);
    expect(state.rememberedDirs, isEmpty);
    expect(File(joinPath(workspace.path, 'a.txt')).readAsStringSync(), 'old');
    expect(find.byType(Dialog), findsNothing);
  });

  testWidgets('the override never writes the global card', (tester) async {
    final state = FakeDownloadState();
    await _pumpDialog(
      tester,
      state: state,
      fileName: 'a.txt',
      expectedSha1: 'd' * 40,
    );
    await tester.tap(find.text('Skip identical'));
    await tester.pump();
    await tester.enterText(find.byType(TextField), workspace.path);
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Download'));
    await tester.pumpAndSettle();
    expect(state.downloadCollision, isNull);
    expect(state.rememberedDirs, [workspace.path]); // dir yes, mode never
  });

  testWidgets('failed enqueue stays open with the loud error inline; nothing '
      'is remembered', (tester) async {
    final state = FakeDownloadState()..enqueueSucceeds = false;
    await _pumpDialog(
      tester,
      state: state,
      fileName: 'a.txt',
      expectedSha1: 'd' * 40,
    );
    await tester.enterText(find.byType(TextField), workspace.path);
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Download'));
    await tester.pumpAndSettle();
    expect(state.enqueued, isEmpty);
    expect(state.rememberedDirs, isEmpty);
    expect(find.text('Download “a.txt”'), findsOneWidget); // still open
    expect(_dialogText(tester), contains('engine refused the download'));
  });

  test('nextFreeName mints 1, 2 … around real files; joinPath tolerates a '
      'trailing slash', () async {
    await File(joinPath(workspace.path, 'a.txt')).writeAsString('x');
    expect(nextFreeName(workspace.path, 'a.txt'), 'a (1).txt');
    await File(joinPath(workspace.path, 'a (1).txt')).writeAsString('x');
    expect(nextFreeName(workspace.path, 'a.txt'), 'a (2).txt');
    expect(nextFreeName(workspace.path, 'no-ext'), 'no-ext (1)');
    expect(
      joinPath('${workspace.path}/', 'a.txt'),
      joinPath(workspace.path, 'a.txt'),
    );
  });
}
