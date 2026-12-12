import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Android waits 300 ms after route disposal before refocusing', (
    WidgetTester tester,
  ) async {
    final binding = tester.binding.defaultBinaryMessenger;
    final focusMessages = <Map<Object?, Object?>>[];
    binding.setMockDecodedMessageHandler<Object?>(
      SystemChannels.accessibility,
      (message) async {
        if (message is Map<Object?, Object?> && message['type'] == 'focus') {
          focusMessages.add(message);
        }
        return null;
      },
    );
    final focus = ServicesBinding.instance.accessibilityFocus;
    final previous = focus.value;
    final navigator = GlobalKey<NavigatorState>();
    try {
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xff000000),
          navigatorKey: navigator,
          onGenerateRoute: (settings) => PageRouteBuilder<void>(
            settings: settings,
            pageBuilder: (_, _, _) => const SizedBox.expand(),
          ),
        ),
      );
      await tester.pump();
      focus.value = 5;
      navigator.currentState!.push(
        PageRouteBuilder<void>(
          transitionDuration: Duration.zero,
          reverseTransitionDuration: Duration.zero,
          pageBuilder: (_, _, _) => const SizedBox.expand(),
        ),
      );
      await tester.pump();
      await tester.pump();
      focus.value = 9;
      navigator.currentState!.pop();
      await tester.pump();
      await tester.pump();
      expect(focusMessages, isEmpty);
      await tester.pump(const Duration(milliseconds: 299));
      expect(focusMessages, isEmpty);
      await tester.pump(const Duration(milliseconds: 1));
      expect(focusMessages, <Map<Object?, Object?>>[
        <Object?, Object?>{
          'type': 'focus',
          'nodeId': 5,
          'data': <String, Object?>{},
        },
      ]);
    } finally {
      focus.value = previous;
      binding.setMockDecodedMessageHandler<Object?>(
        SystemChannels.accessibility,
        null,
      );
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));
}
