import 'package:backblaze_gui/pages/connection_page.dart';
import 'package:backblaze_gui/src/rust/api/app_surface.dart';
import 'package:backblaze_gui/src/rust/api/vault_surface.dart' as vault;
import 'package:backblaze_gui/state/app_state.dart';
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

/// Fakes for the surface state: no rust call survives, but every row verb
/// routes through AppState so the real flow is the thing under test.
class FakeAppState extends AppState {
  FakeAppState(
    this.rows, {
    bool initialRejected = false,
    this.authErrorMessage,
    this.testProfile,
    this.testBuckets = const [],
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
}
