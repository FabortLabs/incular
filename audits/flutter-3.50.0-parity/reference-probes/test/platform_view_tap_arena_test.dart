// Authored: observe the AndroidView's host channel during a competing tap.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('the first unresolved contender receives a tap at sweep', (
    tester,
  ) async {
    final touches = <Object?>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
      call,
    ) async {
      if (call.method == 'create') {
        return 7;
      }
      if (call.method == 'touch') {
        touches.add((call.arguments as List<Object?>)[3]);
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(
        SystemChannels.platform_views,
        null,
      ),
    );
    var taps = 0;
    await tester.pumpWidget(
      Center(
        child: GestureDetector(
          onTap: () => taps++,
          child: const SizedBox(
            width: 200,
            height: 100,
            child: AndroidView(
              viewType: 'webview',
              layoutDirection: TextDirection.ltr,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final pointer = await tester.startGesture(const Offset(400, 300));
    expect(touches, isEmpty);
    expect(taps, 0);
    await pointer.up();
    await tester.pump();
    expect(touches, [0, 1]);
    expect(taps, 0);
  });
}
