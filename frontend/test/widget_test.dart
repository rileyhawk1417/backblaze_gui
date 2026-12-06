import 'package:backblaze_gui/main.dart';
import 'package:flutter/material.dart';
import 'package:backblaze_gui/state/app_state.dart';
import 'package:backblaze_gui/src/rust/api/app_surface.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('slice-1 shell renders rail destinations + theme toggle', (
    tester,
  ) async {
    await tester.pumpWidget(const BackblazeGuiApp());
    expect(find.text('Connection — backblaze_gui'), findsOneWidget);
    expect(find.byType(NavigationRail), findsOneWidget);
    expect(find.text('Storage'), findsOneWidget);
    expect(find.text('Transfers'), findsOneWidget);
    expect(find.text('Diagnostics'), findsOneWidget);
    expect(find.text('Connect to Backblaze B2'), findsOneWidget);

    // rail navigation swaps pages — Transfers guards on a live connection
    await tester.tap(find.text('Transfers').last);
    await tester.pumpAndSettle();
    expect(find.text('Transfers — backblaze_gui'), findsOneWidget);
    expect(
      find.text('Connect first — the engine rides the live session.'),
      findsOneWidget,
    );

    await tester.tap(find.text('Diagnostics').last);
    await tester.pumpAndSettle();
    expect(find.text('Diagnostics — backblaze_gui'), findsOneWidget);
    expect(find.text('Run boundary lab'), findsOneWidget);
  });

  testWidgets('theme toggle cycles light → dark → system', (tester) async {
    await tester.pumpWidget(const BackblazeGuiApp());
    final state = AppStateScope.of(
      tester.element(find.byType(NavigationRail)),
      listen: false,
    );
    expect(state.themeMode, ThemeMode.system);
    await tester.tap(find.byTooltip('Cycle theme (light → dark → system)'));
    await tester.pump();
    expect(state.themeMode, ThemeMode.light);
    await tester.tap(find.byTooltip('Cycle theme (light → dark → system)'));
    await tester.pump();
    expect(state.themeMode, ThemeMode.dark);
    await tester.tap(find.byTooltip('Cycle theme (light → dark → system)'));
    await tester.pump();
    expect(state.themeMode, ThemeMode.system);
  });

  test('error taxonomy renders per-variant text', () {
    expect(
      AppState.describeError(
        BridgeError.b2(status: 401, code: 'unauthorized', message: 'wrong key'),
      ),
      'B2 401 unauthorized: wrong key',
    );
    expect(
      AppState.describeError(
        BridgeError.b2(
          status: 429,
          code: 'throttled',
          message: 'slow down',
          retryAfter: BigInt.from(7),
        ),
      ),
      'B2 429 throttled: slow down (retry after 7s)',
    );
    expect(
      AppState.describeError(BridgeError.transport(message: 'conn refused')),
      'Network failure: conn refused',
    );
    expect(
      AppState.describeError(
        BridgeError.invalidResponse(what: 'missing x-bz header'),
      ),
      'Malformed B2 response (missing x-bz header) — this is a bug, please report it',
    );
    expect(
      AppState.describeError(
        BridgeError.local(message: 'part planning failed: too many parts'),
      ),
      'Local error: part planning failed: too many parts',
    );
  });
}
