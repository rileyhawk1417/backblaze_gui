// T029 slice 1 — the download collision gate card on the Connection page.
//
// Laws under test (from the locked T029 design):
// - observed truth: the card shows the db-backed mode it read back, never
//   a remembered write; a failed read stays honest (error + retry, no
//   silent assumption of a mode).
// - every mode names what it does; skip-identical names size AND hash.
// - choosing a mode persists via AppState.setDownloadCollision; only the
//   read-back decides what shows.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:backblaze_gui/src/rust/api/app_surface.dart';
import 'package:backblaze_gui/src/rust/api/config_surface.dart' as config;
import 'package:backblaze_gui/src/rust/api/vault_surface.dart' as vault;
import 'package:backblaze_gui/pages/connection_page.dart';
import 'package:backblaze_gui/state/app_state.dart';

ConnectionProfileDto _profile() => ConnectionProfileDto(
  accountId: 'acc-1',
  apiUrl: 'https://api.example.test',
  s3ApiUrl: 'https://s3.example.test',
  downloadUrl: 'https://dl.example.test',
  allowedCapabilities: const ['listBuckets', 'listFiles'],
  allowedBucketIds: const [],
);

class FakeAppState extends AppState {
  FakeAppState() {
    profile = _profile();
    savedConnections = [];
    liveConnectionId = 'a';
    vaultStatus = vault.VaultStatusDto(
      backend: 'keyring',
      degraded: null,
      passphraseRequired: false,
    );
  }

  config.DownloadCollisionDto? stored = config.DownloadCollisionDto.ask;
  bool failRead = false;
  config.DownloadCollisionDto? lastWritten;
  int writes = 0;

  // The page mounts a post-frame usage refresh; tests answer with an
  // empty ledger instead of touching the real db bridge.
  @override
  Future<void> refreshUsage() async {
    usageLoaded = true;
  }

  /// T030 s2 — the usage card's cap read lands in THIS test only as an
  /// offline no-op: the gate card's own error path is what's under test,
  /// and the fake must never touch the db bridge.
  @override
  Future<void> loadDailyCap() async {
    capLoaded = true;
  }

  @override
  Future<void> loadDownloadCollision() async {
    if (failRead) {
      downloadCollision = null;
      configError = 'could not read the settings database: no such file';
    } else {
      downloadCollision = stored;
      configError = null;
    }
    notifyListeners();
  }

  @override
  Future<bool> setDownloadCollision(config.DownloadCollisionDto mode) async {
    lastWritten = mode;
    writes++;
    if (mode == config.DownloadCollisionDto.saveAsNew) {
      // Persist-fails path: loud error, observed truth unchanged.
      configError = 'could not write the setting: database locked';
      notifyListeners();
      return false;
    }
    stored = mode;
    await loadDownloadCollision();
    return true;
  }
}

Future<void> _pump(WidgetTester tester, FakeAppState state) async {
  tester.view.physicalSize = const Size(1080, 2400);
  tester.view.devicePixelRatio = 2.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: AppStateScope(notifier: state, child: const ConnectionPage()),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  group('downloads gate card (T029 s1)', () {
    testWidgets('read-back truth drives the shown mode + sentences', (
      tester,
    ) async {
      final state = FakeAppState();
      await _pump(tester, state);
      expect(state.downloadCollision, config.DownloadCollisionDto.ask);

      // The Ask mode's sentence names the enqueue-time dialog.
      expect(
        find.textContaining('decision dialog when you enqueue'),
        findsOneWidget,
      );

      // Flip to skip-identical: the wrapper persists, the read-back wins,
      // and the sentence names size AND content hash (the user law).
      await tester.tap(find.text('Skip identical'));
      await tester.pumpAndSettle();
      expect(state.lastWritten, config.DownloadCollisionDto.skipIdentical);
      expect(state.writes, 1);
      expect(
        state.downloadCollision,
        config.DownloadCollisionDto.skipIdentical,
      );
      expect(find.textContaining('same size AND content hash'), findsOneWidget);
      expect(find.textContaining('still asks'), findsOneWidget);
      expect(
        find.textContaining('decision dialog when you enqueue'),
        findsNothing,
        reason: 'the sentence always describes the CURRENT mode',
      );
    });

    testWidgets(
      'save-as-new sentence: collision gets name (N).ext, never overwrite',
      (tester) async {
        final state = FakeAppState()
          ..stored = config.DownloadCollisionDto.saveAsNew;
        await _pump(tester, state);
        expect(find.textContaining('name (N).ext'), findsOneWidget);
        expect(find.textContaining('never'), findsOneWidget);
      },
    );

    testWidgets('failed read stays honest: error + retry, no fake selection', (
      tester,
    ) async {
      final state = FakeAppState()..failRead = true;
      await _pump(tester, state);

      expect(state.downloadCollision, isNull);
      expect(
        find.textContaining('could not read the settings database'),
        findsOneWidget,
      );
      expect(find.text('Retry reading the setting'), findsOneWidget);

      // Retry after the disk healed: mode appears, retry control vanishes.
      state.failRead = false;
      state.stored = config.DownloadCollisionDto.skipIdentical;
      await tester.tap(find.text('Retry reading the setting'));
      await tester.pumpAndSettle();
      expect(
        state.downloadCollision,
        config.DownloadCollisionDto.skipIdentical,
      );
      expect(find.text('Retry reading the setting'), findsNothing);
    });

    testWidgets('failed write: false + loud error; observed ask still stands', (
      tester,
    ) async {
      final state = FakeAppState();
      await _pump(tester, state);

      final ok = await state.setDownloadCollision(
        config.DownloadCollisionDto.saveAsNew,
      );
      expect(ok, isFalse);
      expect(state.writes, 1);
      expect(state.configError, contains('database locked'));
      expect(state.downloadCollision, config.DownloadCollisionDto.ask);
      await tester.pumpAndSettle();
      expect(
        find.textContaining('could not write the setting'),
        findsOneWidget,
      );
    });
  });
}
