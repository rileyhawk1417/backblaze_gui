import 'package:backblaze_gui/pages/connection_page.dart';
import 'package:backblaze_gui/src/rust/api/app_surface.dart';
import 'package:backblaze_gui/src/rust/api/transfer_surface.dart' as transfer;
import 'package:backblaze_gui/src/rust/api/vault_surface.dart' as vault;
import 'package:backblaze_gui/state/app_state.dart';
import 'package:backblaze_gui/util/format.dart';
import 'package:flutter/material.dart';

import 'package:flutter_test/flutter_test.dart';

/// T013 slice 1b — the S1 connections list rework + the S3 two-step
/// forget, offline only: the bridge is faked, no FFI, no keyring.
vault.SavedConnectionDto _saved(String id, {String bucket = '', String? name}) {
  final shown = name ?? 'conn $id';
  return vault.SavedConnectionDto(
    connectionId: id,
    displayName: shown,
    keyId: 'key-$id',
    apiUrl: 'https://api.example.test',
    downloadUrl: 'https://dl.example.test',
    bucketName: bucket,
    lastAuthorized: '2026-12-02T00:00:00Z',
  );
}

/// T030 s1 — a ledger row the usage card "reads" offline.
UsageDayDto _usageDay(String day, int up, int down) => UsageDayDto(
  day: day,
  uploadBytes: BigInt.from(up),
  downloadBytes: BigInt.from(down),
  copyBytes: BigInt.zero,
  deletedObjects: BigInt.zero,
  updatedAtUtc: '2026-12-08T00:00:00Z',
);

/// The usage card lives in the connected block — these tests need a live
/// profile without touching vault/auth state.
ConnectionProfileDto _profile() => ConnectionProfileDto(
  accountId: 'acc-1',
  apiUrl: 'https://api.example.test',
  s3ApiUrl: 'https://s3.example.test',
  downloadUrl: 'https://dl.example.test',
  allowedCapabilities: const ['listBuckets', 'listFiles'],
  allowedBucketIds: const [],
);

/// Fakes for the surface state: no rust call survives, but every row verb
/// routes through AppState so the real flow is the thing under test.
class FakeAppState extends AppState {
  FakeAppState(
    this.rows, {
    bool initialRejected = false,
    this.authErrorMessage,
    this.testProfile,
    this.testBuckets = const [],
    this.testUsage = const [],
    this.testCap,
    this.testCapHitDay,
  }) {
    savedConnections = rows;
    vaultStatus = vault.VaultStatusDto(
      backend: 'keyring',
      degraded: null,
      passphraseRequired: false,
    );
    // Connection "a" is live (bucket-less row).
    liveConnectionId = 'a';
    authRejected = initialRejected;
    connectionError = authErrorMessage;
    profile = testProfile;
    buckets = testBuckets;
  }

  final List<vault.SavedConnectionDto> rows;
  final List<String> forgotten = [];
  final List<String> rechecked = [];
  final List<String> usedHere = [];
  final List<(vault.SavedConnectionDto, String)> revalidated = [];
  final List<(String, String, bool)> connects = [];

  /// Seed for the auth state (an initial 401 rejection) and the profile card.
  final String? authErrorMessage;
  final ConnectionProfileDto? testProfile;

  /// Seed for the bucket list the result card resolves names against.
  final List<BucketDto> testBuckets;

  /// Seed for the T030 usage card — the ledger rows the fake "reads".
  final List<UsageDayDto> testUsage;

  /// T030 s2 seeds — the declared cap (bytes or unset) and a stamped
  /// cap-hit day.
  final BigInt? testCap;
  final String? testCapHitDay;
  final List<BigInt?> capWrites = [];

  @override
  Future<void> loadDailyCap() async {
    dailyDownloadCapBytes = testCap;
    capHitDay = testCapHitDay;
    capLoaded = true;
    capError = null;
    notifyListeners();
  }

  @override
  Future<bool> setDailyCap(BigInt? bytes) async {
    capWrites.add(bytes);
    dailyDownloadCapBytes = bytes;
    notifyListeners();
    return true;
  }

  @override
  Future<void> refreshUsage() async {
    // The test's ledger is fixed at construction; postFrame refreshes
    // "land" without an FFI round-trip.
    usageLedger
      ..clear()
      ..addAll(testUsage);
    usageLoaded = true;
  }

  @override
  Future<bool> restoreSaved(String connectionId, {String? notice}) async {
    usedHere.add(connectionId);
    return true;
  }

  @override
  Future<bool> recheckSaved(String connectionId) async {
    rechecked.add(connectionId);
    return true;
  }

  @override
  Future<void> forgetSaved(String connectionId) async {
    forgotten.add(connectionId);
  }

  @override
  Future<bool> revalidateSaved(
    vault.SavedConnectionDto row, {
    String? appKey,
    String? fallbackPassphrase,
  }) async {
    revalidated.add((row, appKey ?? ''));
    return true;
  }

  @override
  Future<void> connect(
    String keyId,
    String appKey, {
    bool save = false,
    String? connectionName,
    String? fallbackPassphrase,
  }) async {
    connects.add((keyId, appKey, save));
  }
}

Future<FakeAppState> _pump(WidgetTester tester, FakeAppState state) async {
  // Tall viewport: the page is a lazy ListView, the saved rows + boot-law
  // footer live below the default test fold. dpr 2 keeps logical sizes
  // conventional (540x1200 logical).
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
  await tester.pump();
  return state;
}

Future<FakeAppState> _pumpTwoRows(WidgetTester tester) => _pump(
  tester,
  FakeAppState([
    _saved('a', name: 'Main account'),
    _saved('b', bucket: 'dev-bucket', name: 'Archive key'),
  ]),
);

/// Open one row's action menu by its tooltip order (rows render in list
/// order): index 0 = connection "a" (live), index 1 = "b".
Future<void> _openRowMenu(WidgetTester tester, int index) async {
  await tester.tap(find.byTooltip('Connection actions').at(index));
  await tester.pumpAndSettle();
}

Future<void> _closeMenu(WidgetTester tester) async {
  // Popup menus close on an outside tap; Escape is not a menu shortcut
  // under the test bindings.
  await tester.tapAt(const Offset(10, 10));
  await tester.pumpAndSettle();
}

bool _forgetButtonEnabled(WidgetTester tester) {
  final button = tester.widget<FilledButton>(
    find.widgetWithText(FilledButton, 'Forget'),
  );
  return button.onPressed != null;
}

/// The step-2 dialog's field — scoped so the page's own app-key field
/// never matches.
Finder _dialogField(WidgetTester tester) => find.descendant(
  of: find.byType(AlertDialog),
  matching: find.byType(TextField),
);

void main() {
  testWidgets('footer carries the boot law and rows carry the locked verbs', (
    tester,
  ) async {
    final state = await _pumpTwoRows(tester);
    expect(
      find.text(
        'When exactly one connection is saved, this app quietly reconnects it at launch.',
      ),
      findsOneWidget,
    );
    final live = state.rows.first;
    expect(
      find.text('${live.displayName} (in use here)'),
      findsOneWidget,
      reason: 'the live row says so instead of hiding its state',
    );

    // Live row: "Use here" is off (it already is here), others on.
    // Generic-type finders never match runtime types (PopupMenuItem<
    // String> vs PopupMenuItem<dynamic>), so inspect with a predicate —
    // `is` ignores generics.
    await _openRowMenu(tester, 0);
    final allItems = tester
        .widgetList<PopupMenuItem>(
          find.byWidgetPredicate((w) => w is PopupMenuItem),
        )
        .toList();
    PopupMenuItem item(String label) => allItems.firstWhere(
      (w) => ((w.child as Text?)?.data ?? '').contains(label),
    );
    expect(item('Use here').enabled, isFalse);
    expect(item('Re-check key').enabled, isTrue);
    expect(item('Forget…').enabled, isTrue);
    await _closeMenu(tester);

    // Other row: "Use here" is available.
    await _openRowMenu(tester, 1);
    final otherItems = tester
        .widgetList<PopupMenuItem>(
          find.byWidgetPredicate((w) => w is PopupMenuItem),
        )
        .toList();
    expect(
      otherItems
          .firstWhere((w) => ((w.child as Text?)?.data ?? '') == 'Use here')
          .enabled,
      isTrue,
    );
    await _closeMenu(tester);
  });

  testWidgets('"Use here" and "Re-check key" route through the state verbs', (
    tester,
  ) async {
    final state = await _pumpTwoRows(tester);
    await _openRowMenu(tester, 1);
    await tester.tap(find.text('Use here'));
    await tester.pumpAndSettle();
    expect(state.usedHere, ['b']);

    await _openRowMenu(tester, 1);
    await tester.tap(find.text('Re-check key'));
    await tester.pumpAndSettle();
    expect(state.rechecked, ['b']);
    expect(state.forgotten, isEmpty);
  });

  testWidgets('forget step 1 cancelled — nothing forgotten', (tester) async {
    final state = await _pumpTwoRows(tester);
    await _openRowMenu(tester, 1);
    await tester.tap(find.text('Forget…'));
    await tester.pumpAndSettle();
    expect(find.text('Forget "Archive key"?'), findsOneWidget);
    expect(
      find.textContaining('Unfinished transfers for this bucket stay on disk'),
      findsOneWidget,
    );
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(state.forgotten, isEmpty);
  });

  testWidgets(
    'forget step 2 on a bucket-bound row: exact bucket name unlocks the '
    'button, wrong word keeps it locked',
    (tester) async {
      final state = await _pumpTwoRows(tester);
      await _openRowMenu(tester, 1);
      await tester.tap(find.text('Forget…'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Continue'));
      await tester.pumpAndSettle();
      // Step 2 shows the device-local law line.
      expect(find.textContaining('Backblaze keeps the key'), findsOneWidget);
      await tester.enterText(_dialogField(tester), 'dev-bucke');
      await tester.pump();
      expect(_forgetButtonEnabled(tester), isFalse);
      await tester.enterText(_dialogField(tester), 'dev-bucket');
      await tester.pump();
      expect(_forgetButtonEnabled(tester), isTrue);
      await tester.tap(find.text('Forget'));
      await tester.pumpAndSettle();
      expect(state.forgotten, ['b']);
    },
  );

  testWidgets(
    'forget step 2 without a bucket: the connection name is the word',
    (tester) async {
      final state = await _pumpTwoRows(tester);
      await _openRowMenu(tester, 0);
      await tester.tap(find.text('Forget…'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Continue'));
      await tester.pumpAndSettle();
      await tester.enterText(_dialogField(tester), 'main account');
      await tester.pump();
      expect(_forgetButtonEnabled(tester), isFalse, reason: 'exact match only');
      await tester.enterText(_dialogField(tester), 'Main account');
      await tester.pump();
      expect(_forgetButtonEnabled(tester), isTrue);
      await tester.tap(find.text('Forget'));
      await tester.pumpAndSettle();
      expect(state.forgotten, ['a']);
    },
  );

  // --- T013 slice 2 ---

  testWidgets('a B2-rejected connect shows the friendly rejected card', (
    tester,
  ) async {
    await _pump(
      tester,
      FakeAppState(
        [_saved('a', name: 'Main account')],
        initialRejected: true,
        authErrorMessage: 'B2 401 bad_auth_token: Unable to authorize account',
      ),
    );
    expect(find.text('Connect to Backblaze B2'), findsOneWidget);
    expect(
      find.textContaining(
        'That key was rejected. Re-copy it from the Backblaze website.',
      ),
      findsOneWidget,
      reason: 'the S2 headline replaces the raw wall of code',
    );
    expect(
      find.textContaining('Unable to authorize account'),
      findsOneWidget,
      reason: 'the exact b2 code stays visible for the record',
    );
  });

  testWidgets('profile card carries the restricted-scope result card', (
    tester,
  ) async {
    await _pump(
      tester,
      FakeAppState(
        [_saved('a', name: 'Main account')],
        testBuckets: const [
          BucketDto(
            bucketId: 'bid-1',
            bucketName: 'dev-bucket',
            bucketType: 'allPrivate',
            recycleDays: null,
            canWriteBuckets: true,
          ),
        ],
        testProfile: ConnectionProfileDto(
          accountId: 'acc-1',
          apiUrl: 'https://api.example.test',
          s3ApiUrl: 'https://s3.example.test',
          downloadUrl: 'https://dl.example.test',
          allowedCapabilities: const ['listBuckets', 'listFiles'],
          allowedBucketIds: const ['bid-1'],
        ),
      ),
    );
    // The usage card sits between Downloads and this card — scroll like a
    // real user instead of growing the viewport forever.
    await tester.drag(find.byType(ListView).first, const Offset(0, -600));
    await tester.pump();
    expect(
      find.text('This key works with: dev-bucket'),
      findsOneWidget,
      reason: 'the id resolves to a name through the fetched bucket list',
    );
    expect(find.text('What it can do here:'), findsOneWidget);
    expect(find.text('listBuckets'), findsOneWidget);
    expect(find.text('listFiles'), findsOneWidget);
    expect(
      find.textContaining('These words come from Backblaze'),
      findsOneWidget,
    );
  });

  testWidgets('an all-buckets key reads every-bucket on the result card', (
    tester,
  ) async {
    await _pump(
      tester,
      FakeAppState(
        [_saved('a', name: 'Main account')],
        testProfile: ConnectionProfileDto(
          accountId: 'acc-1',
          apiUrl: 'https://api.example.test',
          s3ApiUrl: 'https://s3.example.test',
          downloadUrl: 'https://dl.example.test',
          allowedCapabilities: const ['listBuckets'],
          allowedBucketIds: const [],
        ),
      ),
    );
    // The usage card sits between Downloads and this card — scroll like a
    // real user instead of growing the viewport forever.
    await tester.drag(find.byType(ListView).first, const Offset(0, -600));
    await tester.pump();
    expect(
      find.text('This key works with: every bucket on this Backblaze account'),
      findsOneWidget,
    );
  });

  testWidgets(
    'row tap opens edit mode: locked identity, locked name, re-check CTA',
    (tester) async {
      final state = await _pumpTwoRows(tester);
      await tester.tap(find.text('Archive key'));
      await tester.pumpAndSettle();
      expect(find.text('Edit connection'), findsOneWidget);
      expect(find.text('Save for next launch'), findsNothing);

      final keyIdField = tester.widget<TextField>(
        find.widgetWithText(TextField, 'Account key ID'),
      );
      expect(keyIdField.enabled, isFalse, reason: 'the key id is the identity');
      expect(keyIdField.controller!.text, 'key-b');
      final nameField = tester.widget<TextField>(
        find.widgetWithText(TextField, 'Connection name'),
      );
      expect(nameField.enabled, isFalse, reason: 'edit law: name locked');
      expect(nameField.controller!.text, 'Archive key');

      // Empty key: the stored key is re-checked through the edit verb.
      await tester.tap(find.text('Re-check key'));
      await tester.pumpAndSettle();
      expect(state.revalidated.single.$1.connectionId, 'b');
      expect(state.revalidated.single.$2, isEmpty);
      expect(find.text('Connect to Backblaze B2'), findsOneWidget);
    },
  );

  testWidgets('edit mode with a typed key routes the replacement through '
      'revalidateSaved; Cancel returns to add mode', (tester) async {
    final state = await _pumpTwoRows(tester);
    await tester.tap(find.text('Archive key'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.widgetWithText(TextField, 'Application key'),
      'replacement-secret',
    );
    await tester.tap(find.text('Re-check key'));
    await tester.pumpAndSettle();
    expect(state.revalidated.single.$1.connectionId, 'b');
    expect(state.revalidated.single.$2, 'replacement-secret');

    // Cancel path: back to the add-mode form.
    await tester.tap(find.text('Archive key'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.text('Connect to Backblaze B2'), findsOneWidget);
    expect(find.text('Save for next launch'), findsOneWidget);
    expect(state.revalidated, hasLength(1), reason: 'cancel re-checks nothing');
  });

  testWidgets('add mode still routes connect through the state verb', (
    tester,
  ) async {
    final state = await _pumpTwoRows(tester);
    await tester.enterText(
      find.widgetWithText(TextField, 'Account key ID'),
      'net-key',
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Application key'),
      'net-secret',
    );
    await tester.tap(find.text('Connect'));
    await tester.pumpAndSettle();
    expect(state.connects.single, ('net-key', 'net-secret', false));
  });

  // ---- T030 s1 — the wire-usage card

  testWidgets('usage card speaks the ledger and its honest explainer', (
    tester,
  ) async {
    // Fixture day is a FIXED PAST date on purpose: the card labels the
    // current UTC day "Today" (_dayLabel), so a "today"-relative fixture
    // de-labels itself at the UTC midnight boundary and the raw-day finder
    // goes 0 (the 2026-12-08 flake). Also assert the Today branch honestly:
    // a same-day row must render "Today", not the raw stamp.
    await _pump(
      tester,
      FakeAppState(
        [_saved('a')],
        testProfile: _profile(),
        testUsage: [
          _usageDay('2026-11-30', 10, 2560),
          _usageDay(utcDayStamp(DateTime.now()), 3, 1),
        ],
      ),
    );
    expect(find.text('Wire usage (this app)'), findsOneWidget);
    expect(find.textContaining('2026-11-30'), findsOneWidget);
    expect(find.textContaining('Today:'), findsOneWidget);
    expect(find.textContaining('↑ 10 B'), findsOneWidget);
    expect(find.textContaining('↓ 2.5 KiB'), findsOneWidget);
    expect(
      find.textContaining("apps can't read that"),
      findsOneWidget,
      reason: 'the card says plainly that the console owns the true totals',
    );
  });

  testWidgets('usage card is honest when the ledger is empty', (tester) async {
    await _pump(tester, FakeAppState([_saved('a')], testProfile: _profile()));
    expect(find.text('No wire traffic recorded yet.'), findsOneWidget);
  });

  // ---- T030 s2 — declared cap, percent guardrails, cap-hit state

  testWidgets(
    'a declared cap renders the today percent with no guardrail below 80%',
    (tester) async {
      await _pump(
        tester,
        FakeAppState(
          [_saved('a')],
          testProfile: _profile(),
          testUsage: [
            _usageDay(utcDayStamp(DateTime.now()), 0, 100 * 1000000000),
          ],
          testCap: BigInt.from(250 * 1000000000),
        ),
      );
      await tester.pump();
      expect(
        find.textContaining('40% of your 250 GB daily download cap'),
        findsOneWidget,
      );
      expect(find.textContaining('Over 80%'), findsNothing);
      expect(find.textContaining('Cap nearly gone'), findsNothing);
    },
  );

  testWidgets('exactly 80% speaks the warn sentence, not the loud one', (
    tester,
  ) async {
    await _pump(
      tester,
      FakeAppState(
        [_saved('a')],
        testProfile: _profile(),
        testUsage: [_usageDay(utcDayStamp(DateTime.now()), 0, 8 * 1000000000)],
        testCap: BigInt.from(10 * 1000000000),
      ),
    );
    expect(
      find.textContaining('80% of your 10 GB daily download cap'),
      findsOneWidget,
    );
    expect(find.textContaining('Over 80% of the cap'), findsOneWidget);
    expect(find.textContaining('Cap nearly gone'), findsNothing);
    // One AppState per pump: the gate-card law reads on first build only,
    // so a second pumpWidget with a new state silently re-uses this
    // page's State and never re-loads — per-scenario cases instead.
  });

  testWidgets('95%+ speaks the loud sentence', (tester) async {
    await _pump(
      tester,
      FakeAppState(
        [_saved('a')],
        testProfile: _profile(),
        testUsage: [_usageDay(utcDayStamp(DateTime.now()), 0, 96 * 100000000)],
        testCap: BigInt.from(10 * 1000000000),
      ),
    );
    expect(
      find.textContaining('96% of your 10 GB daily download cap'),
      findsOneWidget,
    );
    expect(find.textContaining('Cap nearly gone'), findsOneWidget);
  });

  testWidgets(
    'a cap-hit stamp renders the reset-wait state, not just an error line',
    (tester) async {
      await _pump(
        tester,
        FakeAppState(
          [_saved('a')],
          testProfile: _profile(),
          testCap: BigInt.from(250 * 1000000000),
          testCapHitDay: utcDayStamp(DateTime.now()),
        ),
      );
      await tester.pump();
      expect(
        find.textContaining('Daily download cap hit today'),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'an unset cap explains where the number comes from and offers the editor',
    (tester) async {
      await _pump(
        tester,
        FakeAppState([_saved('a')], testProfile: _profile()),
      );
      await tester.pump();
      expect(
        find.textContaining('Declare your daily download cap'),
        findsOneWidget,
      );
      expect(find.text('Daily cap (GB)'), findsOneWidget);
      expect(find.text('Save cap'), findsOneWidget);
    },
  );

  testWidgets('saving a typed GB persists bytes at console units', (tester) async {
    final state = FakeAppState([_saved('a')], testProfile: _profile());
    await _pump(tester, state);
    expect(find.text('Daily cap (GB)'), findsOneWidget);
    // The editor sits at the card's bottom — scroll it into the hit-test
    // area like a user before tapping.
    await tester.drag(find.byType(ListView).first, const Offset(0, -600));
    await tester.pump();
    await tester.enterText(find.widgetWithText(TextField, 'Daily cap (GB)'), '250');
    await tester.tap(find.text('Save cap'));
    await tester.pump();
    expect(state.capWrites.single, BigInt.from(250) * BigInt.from(1000000000));
  });

  testWidgets('a mid-flight cap failure stamps today via the event path', (
    tester,
  ) async {
    final state = FakeAppState(
      [_saved('a')],
      testProfile: _profile(),
      testCap: BigInt.from(250 * 1000000000),
    );
    await _pump(tester, state);
    state.applyEngineEvent(
      transfer.TransferEventDto_Failed(
        jobId: BigInt.one,
        error:
            'b2 error 403 (download_cap_exceeded): Cap exceeded — no more '
            'downloads until tomorrow.',
      ),
    );
    await tester.pump();
    expect(state.capHitDay, utcDayStamp(DateTime.now()));
  });
}
