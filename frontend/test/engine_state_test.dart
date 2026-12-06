import 'package:backblaze_gui/state/app_state.dart';
import 'package:backblaze_gui/src/rust/api/transfer_surface.dart' as transfer;
import 'package:flutter_test/flutter_test.dart';

/// T012 slice 2 — the event reducer folds the stream into the snapshot map.
/// Offline by construction: `applyEngineEvent` runs the exact listener path
/// with zero Rust involved.
void main() {
  test('queued seeds a skeleton snapshot the stream then patches', () {
    final state = AppState();
    state.applyEngineEvent(
      transfer.TransferEventDto.queued(
        jobId: BigInt.one,
        connectionId: BigInt.from(2),
        name: 'big.tar',
        kind: transfer.JobKindDto.upload,
      ),
    );
    final job = state.jobs[BigInt.one]!;
    expect(job.kind, transfer.JobKindDto.upload);
    expect(job.name, 'big.tar');
    expect(job.state, transfer.JobStateDto.queued);
    expect(job.bytesTotal, BigInt.zero);
    expect(job.outcome, isNull);
    expect(job.attempts, 0);
  });

  test('progress patches bytes only — the rest of the row survives', () {
    final state = AppState()
      ..applyEngineEvent(
        transfer.TransferEventDto.queued(
          jobId: BigInt.one,
          connectionId: BigInt.two,
          name: 'a',
          kind: transfer.JobKindDto.download,
        ),
      );
    state.applyEngineEvent(
      transfer.TransferEventDto.stateChanged(
        jobId: BigInt.one,
        from: transfer.JobStateDto.queued,
        to: transfer.JobStateDto.running,
      ),
    );
    state.applyEngineEvent(
      transfer.TransferEventDto.progress(
        jobId: BigInt.one,
        bytesDone: BigInt.from(400),
        bytesTotal: BigInt.from(1000),
      ),
    );
    final job = state.jobs[BigInt.one]!;
    expect(job.state, transfer.JobStateDto.running); // state untouched
    expect(job.bytesDone, BigInt.from(400));
    expect(job.bytesTotal, BigInt.from(1000));
    expect(job.name, 'a'); // identity untouched
  });

  test('retry notes accumulate per job without touching the row', () {
    final state = AppState();
    final id = BigInt.from(5);
    state.applyEngineEvent(
      transfer.TransferEventDto.queued(
        jobId: id,
        connectionId: BigInt.two,
        name: 'n',
        kind: transfer.JobKindDto.upload,
      ),
    );
    state.applyEngineEvent(
      transfer.TransferEventDto.retryScheduled(
        jobId: id,
        attempt: 2,
        delayMs: BigInt.from(500),
        reason: '503 too busy',
      ),
    );
    expect(state.retryNotes[id], 'retry 2 after 500ms — 503 too busy');
    expect(state.jobs[id]!.state, transfer.JobStateDto.queued); // no state flip
  });

  test('completed outcomes settle state + outcome exactly', () {
    final state = AppState();
    final id = BigInt.one;
    state.applyEngineEvent(
      transfer.TransferEventDto.queued(
        jobId: id,
        connectionId: BigInt.two,
        name: 'a',
        kind: transfer.JobKindDto.download,
      ),
    );

    state.applyEngineEvent(
      transfer.TransferEventDto.completed(
        jobId: id,
        outcome: transfer.JobOutcomeDto.cancelled(),
      ),
    );
    var job = state.jobs[id]!;
    expect(job.state, transfer.JobStateDto.done);
    expect(job.outcome, isA<transfer.JobOutcomeDto_Cancelled>());

    // a later patch must never strip the settled outcome
    state.applyEngineEvent(
      transfer.TransferEventDto.progress(
        jobId: id,
        bytesDone: BigInt.from(9),
        bytesTotal: BigInt.from(9),
      ),
    );
    job = state.jobs[id]!;
    expect(job.outcome, isA<transfer.JobOutcomeDto_Cancelled>());
    expect(job.state, transfer.JobStateDto.done);
  });

  test('failed event lands the error message as the outcome', () {
    final state = AppState();
    final id = BigInt.one;
    state.applyEngineEvent(
      transfer.TransferEventDto.queued(
        jobId: id,
        connectionId: BigInt.two,
        name: 'a',
        kind: transfer.JobKindDto.upload,
      ),
    );
    state.applyEngineEvent(
      transfer.TransferEventDto.failed(jobId: id, error: 'disk went away'),
    );
    final job = state.jobs[id]!;
    expect(job.state, transfer.JobStateDto.failed);
    expect(job.outcome, isA<transfer.JobOutcomeDto_Failed>());
    expect(
      (job.outcome as transfer.JobOutcomeDto_Failed).message,
      'disk went away',
    );
  });

  test('events for unknown jobs are ignored (attach raced ahead)', () {
    final state = AppState();
    final ghost = BigInt.from(999);
    state.applyEngineEvent(
      transfer.TransferEventDto.stateChanged(
        jobId: ghost,
        from: transfer.JobStateDto.queued,
        to: transfer.JobStateDto.running,
      ),
    );
    state.applyEngineEvent(
      transfer.TransferEventDto.progress(
        jobId: ghost,
        bytesDone: BigInt.one,
        bytesTotal: BigInt.two,
      ),
    );
    expect(state.jobs.containsKey(ghost), isFalse);
  });
}
