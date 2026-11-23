import 'package:backblaze_gui/main.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('shell renders placeholder + lab entry', (tester) async {
    await tester.pumpWidget(const BackblazeGuiApp());
    expect(find.text('backblaze_gui shell — T002'), findsOneWidget);
    expect(find.text('Open Boundary Lab'), findsOneWidget);
  });
}
