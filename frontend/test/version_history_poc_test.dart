import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:backblaze_gui/poc/version_history_poc.dart';

void main() {
  // Viewport law (4b/4c): tall cards push controls below the default fold.
  late WidgetTester tester;
  Future<void> pumpForTest() async {
    tester.view.physicalSize = const Size(1200, 2200);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(PocApp(mode: PocMode.row));
    await tester.pumpAndSettle();
  }

  testWidgets('POC row mode: expanding a version row shows its info list', (
    t,
  ) async {
    tester = t;
    await pumpForTest();
    expect(find.text('Version details'), findsNothing);
    // v5 = 2026-11-27 22:03 (third row).
    await tester.tap(find.text('2026-11-27 22:03'));
    await tester.pumpAndSettle();
    expect(find.text('Version details'), findsOneWidget);
    expect(find.text('File id'), findsOneWidget);
    expect(find.text('4_v5_keynote'), findsOneWidget);
  });

  testWidgets(
    'POC law: restore is disabled when the content is already current '
    '(same sha1 as head), and tapping it opens nothing',
    (t) async {
      tester = t;
      await pumpForTest();
      // v6 shares the head sha1 — labeled 2026-12-01 09:40.
      await tester.tap(find.text('2026-12-01 09:40'));
      await tester.pumpAndSettle();
      expect(find.text('Restore this file version'), findsOneWidget);
      // Behavioral (flutter-3.38 law): a DISABLED restore tap opens nothing.
      await tester.tap(find.text('Restore this file version'));
      await tester.pumpAndSettle();
      expect(find.textContaining('never removes anything'), findsNothing);
      expect(find.text('Cancel'), findsNothing);
      expect(
        find.textContaining('already the current content'),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'POC law: restore does not override — confirming ADDS a version row',
    (t) async {
      tester = t;
      await pumpForTest();
      expect(find.textContaining('7 versions'), findsOneWidget);
      await tester.tap(find.text('2026-11-27 22:03'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Restore this file version'));
      await tester.pumpAndSettle();
      expect(find.textContaining('never removes anything'), findsOneWidget);
      await tester.tap(find.text('Restore'));
      await tester.pumpAndSettle();
      // Accumulation made visible: 7 → 8 versions, newest row on top.
      expect(find.textContaining('8 versions'), findsOneWidget);
    },
  );

  testWidgets('POC panel mode: tapping a row fills the right-hand section', (
    t,
  ) async {
    tester = t;
    tester.view.physicalSize = const Size(1200, 2200);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(PocApp(mode: PocMode.panel));
    await tester.pumpAndSettle();
    expect(find.text('Version details'), findsOneWidget);
    // Select the oldest row.
    await tester.tap(find.text('2026-10-28 11:02')) /* scroll if needed */;
    await tester.pumpAndSettle();
    expect(find.text('4_v1_keynote'), findsOneWidget);
  });

  testWidgets('POC dialog mode: real dialog opens with the same content', (
    t,
  ) async {
    tester = t;
    tester.view.physicalSize = const Size(1200, 2200);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(PocApp(mode: PocMode.dialog));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open the real dialog (row mode)'));
    await tester.pumpAndSettle();
    expect(find.text('Version history — keynote-v2.pdf'), findsOneWidget);
    expect(find.textContaining('7 versions'), findsOneWidget);
  });

  testWidgets('POC dialog mode: truncated-walk banner renders loudly', (
    t,
  ) async {
    tester = t;
    tester.view.physicalSize = const Size(1200, 2200);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(PocApp(mode: PocMode.dialog));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open with truncated-walk banner'));
    await tester.pumpAndSettle();
    expect(find.textContaining('hit the page cap'), findsOneWidget);
  });

  testWidgets('POC law: perm-delete is a two-step flow ending in honest copy', (
    t,
  ) async {
    tester = t;
    await pumpForTest();
    // Step 1.
    await tester.tap(find.text('Permanently delete all versions…'));
    await tester.pumpAndSettle();
    expect(find.textContaining('6 versions will be destroyed'), findsOneWidget);
    expect(find.textContaining('Frees about'), findsOneWidget);
    // Step 2.
    await tester.tap(find.text('Review and confirm'));
    await tester.pumpAndSettle();
    expect(find.textContaining('NO undo and NO copy survives'), findsOneWidget);
    expect(find.text('Permanently delete 6 versions'), findsOneWidget);
    // Confirm lands: list empties honestly.
    await tester.tap(find.text('Permanently delete 6 versions'));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('0 versions — this key is gone'),
      findsOneWidget,
    );
  });
}
