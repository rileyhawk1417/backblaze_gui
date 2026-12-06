import 'package:backblaze_gui/pages/transfers_page.dart';
import 'package:backblaze_gui/src/rust/api/transfer_surface.dart' as transfer;
import 'package:backblaze_gui/state/app_state.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

/// T016 4c — batch rows on the Transfers page, offline: no bridge handle,
/// the state is seeded directly. Under test are the locked design laws:
/// collapsed by default (status pill + aggregate bar + one counts line +
/// controls), expanded = live per-child rows sorted running → waiting →
/// failed with done children folded behind "N done above", scroll-capped
/// non-done rows, Retry failed… (T015 law — only failed children) living
/// in the expanded section, and batch children NEVER leaking into the
/// flat job-card list.
void main() {
  transfer.JobSnapshotDto addChild(
    BigInt id,
    String name, {
    transfer.JobKindDto kind = transfer.JobKindDto.copy,
    required transfer.JobStateDto state,
    int bytesDone = 0,
    int bytesTotal = 0,
    transfer.JobOutcomeDto? outcome,
  }) => transfer.JobSnapshotDto(
    jobId: id,
    kind: kind,
    connectionId: BigInt.one,
    name: name,
    state: state,
    outcome: outcome,
    bytesTotal: BigInt.from(bytesTotal),
    bytesDone: BigInt.from(bytesDone),
    attempts: 1,
  );

  transfer.BatchSnapshotDto makeBatch(
    BigInt id, {
    transfer.BatchStateDto state = transfer.BatchStateDto.running,
    int bytesDone = 50,
    int bytesTotal = 100,
  }) => transfer.BatchSnapshotDto(
    batchId: id,
    kind: transfer.BatchKindDto.directoryCopy,
    name: 'docs/ → docs2/',
    state: state,
    childrenTotal: BigInt.from(5),
    childrenDone: BigInt.from(2),
    childrenFailed: BigInt.from(1),
    bytesTotal: BigInt.from(bytesTotal),
    bytesDone: BigInt.from(bytesDone),
  );

  /// Seeds one running batch of 5 children + one standalone job.
  Future<FakeEngineState> pump(
    WidgetTester tester, {
    List<transfer.JobSnapshotDto>? children,
    transfer.BatchSnapshotDto? batch,
    List<transfer.JobSnapshotDto> standaloneJobs = const [],
  }) async {
    // Tall viewport: the Enqueue card is tall and pushes the rows below
    // the fold of the default 800x600 test surface.
    tester.view.physicalSize = const Size(1200, 2400);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final state = FakeEngineState();
    final batch_ = batch ?? makeBatch(BigInt.from(42));
    state.batches[batch_.batchId] = batch_;
    state.batchChildren[batch_.batchId] =
        children ??
        [
          addChild(BigInt.one, 'docs2/a.txt', state: transfer.JobStateDto.done),
          addChild(BigInt.two, 'docs2/b.txt', state: transfer.JobStateDto.done),
          addChild(
            BigInt.from(3),
            'docs2/c.txt',
            state: transfer.JobStateDto.running,
            bytesDone: 44,
            bytesTotal: 100,
          ),
          addChild(
            BigInt.from(4),
            'docs2/d.txt',
            state: transfer.JobStateDto.queued,
          ),
          addChild(
            BigInt.from(5),
            'docs2/e.txt',
            state: transfer.JobStateDto.failed,
            outcome: transfer.JobOutcomeDto_Failed(
              message:
                  "copy of docs2/e.txt failed — destination name "
                  "rejected by B2 (400)",
            ),
          ),
        ];
    // Live copies ride the ordinary jobs map (what the event tail updates).
    for (final child in state.batchChildren.values.expand((c) => c)) {
      state.jobs[child.jobId] = child;
    }
    for (final job in standaloneJobs) {
      state.jobs[job.jobId] = job;
    }
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: AppStateScope(notifier: state, child: const TransfersPage()),
        ),
      ),
    );
    await tester.pumpAndSettle();
    return state;
  }

  testWidgets('collapsed by default: pill, aggregate bar, counts line, '
      'no child rows, no Retry (that lives expanded)', (tester) async {
    await pump(tester);

    expect(find.text('docs/ → docs2/'), findsOneWidget);
    expect(find.text('Running'), findsNothing); // chip label lowercase
    expect(find.text('running'), findsOneWidget);
    expect(
      find.text('2 done · 1 failed · 5 files · 50 B of 100 B'),
      findsOneWidget,
    );
    expect(find.byType(LinearProgressIndicator), findsOneWidget);
    expect(find.byKey(const Key('batch-child:3')), findsNothing);
    expect(
      find.text('Retry failed…'),
      findsNothing,
      reason: 'retry lives in the expanded section',
    );
    expect(find.text('View more'), findsOneWidget);
  });

  testWidgets('expanded: live rows sorted running → waiting → failed, '
      'percent stage, done folded behind "N done above"', (tester) async {
    await pump(tester);
    await tester.tap(find.text('View more'));
    await tester.pumpAndSettle();

    // Order: the running child first, then the waiting one, then the
    // failed sentence; done children stay folded.
    expect(find.byKey(const Key('batch-child:3')), findsOneWidget);
    expect(find.byKey(const Key('batch-child:4')), findsOneWidget);
    expect(find.byKey(const Key('batch-child:5')), findsOneWidget);
    final yRunning = tester
        .getTopLeft(find.byKey(const Key('batch-child:3')))
        .dy;
    final yWaiting = tester
        .getTopLeft(find.byKey(const Key('batch-child:4')))
        .dy;
    final yFailed = tester
        .getTopLeft(find.byKey(const Key('batch-child:5')))
        .dy;
    expect(yRunning, lessThan(yWaiting));
    expect(yWaiting, lessThan(yFailed));

    // Stage lines: verb + percent from byte math; waiting stays plain.
    expect(find.text('copying · 44%'), findsOneWidget);
    expect(find.text('waiting'), findsOneWidget);
    expect(
      find.text(
        "copy of docs2/e.txt failed — destination name rejected by "
        "B2 (400)",
      ),
      findsOneWidget,
      reason: 'failed children surface their error sentence',
    );
    expect(
      find.text('docs2/a.txt'),
      findsNothing,
      reason: 'done children are folded by default',
    );
    expect(find.text('2 done above'), findsOneWidget);

    // Folding the done rows open reveals them as plain 'done' rows.
    await tester.tap(find.text('2 done above'));
    await tester.pumpAndSettle();
    expect(find.text('docs2/a.txt'), findsOneWidget);
    expect(find.text('done'), findsWidgets);
  });

  testWidgets('batch children never leak into the flat job-card list', (
    tester,
  ) async {
    final standalone = addChild(
      BigInt.from(99),
      'standalone.zip',
      kind: transfer.JobKindDto.upload,
      state: transfer.JobStateDto.running,
    );
    await pump(tester, standaloneJobs: [standalone]);
    await tester.tap(find.text('View more'));
    await tester.pumpAndSettle();

    // Batch child names appear exactly once (inside the expanded row); the
    // standalone keeps its own card with the flat Pause affordance.
    expect(find.text('docs2/c.txt'), findsOneWidget);
    expect(find.text('standalone.zip'), findsOneWidget);
    // Two Pause buttons exist — one on the standalone card, one on the
    // batch row (the batch's own controls, not a flat child card).
    expect(find.text('Pause'), findsNWidgets(2));
  });

  testWidgets('done batch: no bar, no pause/cancel; counts remain', (
    tester,
  ) async {
    await pump(
      tester,
      batch: makeBatch(
        BigInt.from(42),
        state: transfer.BatchStateDto.done,
        bytesDone: 100,
        bytesTotal: 100,
      ),
    );
    expect(find.byType(LinearProgressIndicator), findsNothing);
    expect(find.text('Pause'), findsNothing);
    expect(find.text('Cancel'), findsNothing);
    expect(
      find.text('2 done · 1 failed · 5 files · 100 B of 100 B'),
      findsOneWidget,
    );
  });

  testWidgets('controls route to the state batch verbs', (tester) async {
    final state = await pump(tester);
    await tester.tap(find.text('Pause'));
    await tester.pumpAndSettle();
    expect(state.batchVerbCalls, [('pause', BigInt.from(42))]);
  });

  testWidgets('Retry failed… requeues ONLY this batch id (T015 law)', (
    tester,
  ) async {
    final state = await pump(tester);
    await tester.tap(find.text('View more'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('batch-retry-failed')));
    await tester.pumpAndSettle();
    expect(state.batchVerbCalls, [('retry', BigInt.from(42))]);
  });

  testWidgets('scroll cap: 9 non-done children render 8 + "… and 1 more"', (
    tester,
  ) async {
    final children = [
      for (var i = 1; i <= 9; i++)
        addChild(
          BigInt.from(i),
          'docs2/c$i.txt',
          state: transfer.JobStateDto.running,
          bytesDone: 10 * i,
          bytesTotal: 100,
        ),
    ];
    await pump(tester, children: children);
    await tester.tap(find.text('View more'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('batch-child:1')), findsOneWidget);
    expect(find.byKey(const Key('batch-child:8')), findsOneWidget);
    expect(find.byKey(const Key('batch-child:9')), findsNothing);
    expect(find.text('… and 1 more'), findsOneWidget);
  });
}

/// Seeds state directly; bridge handles stay null so no wire call can
/// fire. Batch verbs record their calls instead of reaching the engine.
class FakeEngineState extends AppState {
  final List<(String, BigInt)> batchVerbCalls = [];

  @override
  bool get isConnected => true;

  @override
  Future<void> pauseBatch(BigInt batchId) async {
    batchVerbCalls.add(('pause', batchId));
  }

  @override
  Future<void> resumeBatch(BigInt batchId) async {
    batchVerbCalls.add(('resume', batchId));
  }

  @override
  Future<void> cancelBatch(BigInt batchId) async {
    batchVerbCalls.add(('cancel', batchId));
  }

  @override
  Future<void> retryBatchFailed(BigInt batchId) async {
    batchVerbCalls.add(('retry', batchId));
  }
}
