// T002 Boundary Lab — six FFI crossings, self-driving or manual.
//
// Auto mode (`--dart-define=RUN_BOUNDARY_LAB=true flutter run -d linux`):
// main() runs the probes directly (no UI), prints [LAB][n/6] lines, exits
// 0/1 — that is the log-capture probe harness.
// Manual mode: shell button opens this page; tap probes, watch statuses.

// Probe harness prints on purpose — evidence lines must reach stdout.
// ignore_for_file: avoid_print

import 'package:flutter/material.dart';

import 'src/rust/api/boundary_lab.dart';
import 'src/rust/api/simple.dart';

const _marker = 'LAB';

enum LabStatus { pending, running, pass, fail }

void _log(int n, String name, bool ok, String detail) {
  print('[LAB][$n/6] ${ok ? 'PASS' : 'FAIL'} | $name | $detail');
}

class _ProbeOutcome {
  final bool ok;
  final String detail;
  const _ProbeOutcome(this.ok, this.detail);
}

_ProbeOutcome _probeEcho() {
  // Provisional Personal preset, mirrors app-core capabilities defaults.
  final sent = BoundaryCaps(
    multiConnection: false,
    versionManagement: true,
    permanentDelete: true,
    sharingLinks: false,
    deepSearch: true,
  );
  final got = echoCaps(caps: sent);
  final ok =
      got.multiConnection == sent.multiConnection &&
      got.versionManagement == sent.versionManagement &&
      got.permanentDelete == sent.permanentDelete &&
      got.sharingLinks == sent.sharingLinks &&
      got.deepSearch == sent.deepSearch;
  return _ProbeOutcome(
    ok,
    'sent=[$sent] got=[$got] roundtrip ${ok ? 'identical' : 'DIVERGED'}',
  );
}

String _describe(LabStatus s) => switch (s) {
  LabStatus.pending => 'pending',
  LabStatus.running => 'running',
  LabStatus.pass => 'pass',
  LabStatus.fail => 'fail',
};

_ProbeOutcome _probePage() {
  final first = nextPageAfter(cursor: null);
  final second = nextPageAfter(cursor: first.nextCursor);
  final cursorOk =
      first.entries.length == 3 &&
      first.nextCursor == 3 &&
      !first.truncated &&
      first.entries[0].path == 'bucket/notes/file-1.txt' &&
      second.entries[0].path == 'bucket/notes/file-4.txt';
  return _ProbeOutcome(
    cursorOk,
    'first(${first.entries.length} entries, cursor=${first.nextCursor}'
    ') second-first-path=${second.entries[0].path}',
  );
}

Future<_ProbeOutcome> _probeStream() async {
  final events = <ProgressEvent>[];
  const ticks = 10, tickMs = 20;
  final watch = Stopwatch()..start();
  await for (final event in progressStream(
    totalTicks: ticks,
    tickMs: BigInt.from(tickMs),
  )) {
    events.add(event);
  }
  watch.stop();
  var monotonic = true;
  for (var i = 1; i < events.length; i++) {
    if (events[i - 1].done + 1 != events[i].done) monotonic = false;
  }
  final ok =
      events.length == ticks &&
      monotonic &&
      events.last.done == ticks &&
      events.last.total == ticks;
  return _ProbeOutcome(
    ok,
    'events=${events.length} monotonic=$monotonic wall=${watch.elapsedMilliseconds}ms',
  );
}

Future<_ProbeOutcome> _probeError() async {
  final okSide = await fallibleStep(shouldFail: false);
  Object? caught;
  try {
    await fallibleStep(shouldFail: true);
  } catch (e) {
    caught = e;
  }
  final ok = okSide == 'step-ran' && caught is LabError;
  return _ProbeOutcome(
    ok,
    'ok-side=$okSide caught=${caught.runtimeType}: $caught',
  );
}

Future<_ProbeOutcome> _probePanic() async {
  Object? caught;
  try {
    await panicStep();
  } catch (e) {
    caught = e;
  }
  // Process alive check: a follow-up call must still work after the panic.
  final caps = echoCaps(
    caps: const BoundaryCaps(
      multiConnection: false,
      versionManagement: true,
      permanentDelete: true,
      sharingLinks: false,
      deepSearch: true,
    ),
  );
  final ok = caught != null && caps.deepSearch;
  return _ProbeOutcome(
    ok,
    'caught=${caught?.runtimeType}: $caught | follow-up-call-alive',
  );
}

Future<_ProbeOutcome> _probeResource() async {
  // frb async constructor: opaque handles are allocated via an awaited call.
  final resource = await createLabResource();
  var disposeOk = true;
  try {
    resource.dispose();
  } catch (e) {
    disposeOk = false;
    print('[LAB][resource] dispose() threw: $e');
  }
  await Future<void>.delayed(const Duration(milliseconds: 50));
  // frb maps Rust u64 → Dart BigInt: keep the real type, compare properly.
  final drops = await labResourceDropCount();
  final ok = disposeOk && drops == BigInt.from(1);
  return _ProbeOutcome(ok, 'disposeOk=$disposeOk dropCount=$drops');
}

/// All six probes. Returns true when every boundary behaves.
Future<bool> runProbes({
  void Function(int n, String name, bool ok, String detail)? onResult,
}) async {
  final names = [
    'echo-dto',
    'cursor-page',
    'progress-stream',
    'typed-error',
    'boundary-panic',
    'resource-drop',
  ];
  final outcomes = <bool>[];
  final echo = _probeEcho();
  outcomes.add(echo.ok);
  onResult?.call(1, names[0], echo.ok, echo.detail);
  final page = _probePage();
  outcomes.add(page.ok);
  onResult?.call(2, names[1], page.ok, page.detail);
  final stream = await _probeStream();
  outcomes.add(stream.ok);
  onResult?.call(3, names[2], stream.ok, stream.detail);
  final error = await _probeError();
  outcomes.add(error.ok);
  onResult?.call(4, names[3], error.ok, error.detail);
  final panic = await _probePanic();
  outcomes.add(panic.ok);
  onResult?.call(5, names[4], panic.ok, panic.detail);
  final resource = await _probeResource();
  outcomes.add(resource.ok);
  onResult?.call(6, names[5], resource.ok, resource.detail);
  return outcomes.every((ok) => ok);
}

/// Auto mode: run everything, report, exit code. Never builds UI.
Future<int> runBoundaryLabAuto() async {
  print('[$_marker] boundary lab (auto)');
  final syncGreet = greet(name: 'Tom');
  print('[LAB][0/6] PREP | sync-greet | $syncGreet');
  final allOk = await runProbes(onResult: _log);
  print('[LAB] ${allOk ? 'ALL-PASS' : 'HAD-FAILURES'}');
  return allOk ? 0 : 1;
}

/// Manual mode page.
class BoundaryLabPage extends StatefulWidget {
  const BoundaryLabPage({super.key});

  @override
  State<BoundaryLabPage> createState() => _BoundaryLabPageState();
}

class _BoundaryLabPageState extends State<BoundaryLabPage> {
  final statuses = <String, LabStatus>{
    'echo-dto': LabStatus.pending,
    'cursor-page': LabStatus.pending,
    'progress-stream': LabStatus.pending,
    'typed-error': LabStatus.pending,
    'boundary-panic': LabStatus.pending,
    'resource-drop': LabStatus.pending,
  };
  String lastDetail = '—';

  Future<void> _runAll() async {
    setState(() => statuses.updateAll((key, value) => LabStatus.pending));
    await runProbes(
      onResult: (n, name, ok, detail) {
        setState(() {
          statuses[name] = ok ? LabStatus.pass : LabStatus.fail;
          lastDetail =
              '[LAB][$n/6] ${_describe(ok ? LabStatus.pass : LabStatus.fail)} | $name | $detail';
        });
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Scaffold(
      appBar: AppBar(title: const Text('Boundary Lab (T002)')),
      body: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          FilledButton.icon(
            icon: const Icon(Icons.play_arrow),
            label: const Text('Run all probes'),
            onPressed: _runAll,
          ),
          const SizedBox(height: 16),
          for (final entry in statuses.entries)
            ListTile(
              leading: switch (entry.value) {
                LabStatus.pass => const Icon(
                  Icons.check_circle,
                  color: Colors.green,
                ),
                LabStatus.fail => const Icon(Icons.error, color: Colors.red),
                LabStatus.running => const Icon(Icons.hourglass_top),
                LabStatus.pending => const Icon(Icons.circle_outlined),
              },
              title: Text(entry.key),
            ),
          const SizedBox(height: 16),
          Text(lastDetail, style: theme.textTheme.bodySmall),
        ],
      ),
    );
  }
}
