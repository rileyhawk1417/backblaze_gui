import 'package:backblaze_gui/main.dart';
import 'package:backblaze_gui/src/rust/frb_generated.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => await RustLib.init());
  testWidgets('shell renders over a live Rust runtime', (tester) async {
    await tester.pumpWidget(const BackblazeGuiApp());
    expect(find.text('backblaze_gui shell — T002'), findsOneWidget);
    expect(find.text('Open Boundary Lab'), findsOneWidget);
  });
}
