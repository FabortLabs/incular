import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Replacing UIKit recognizer types rejects the held gesture but keeps its native view',
    (tester) async {
      final calls = <MethodCall>[];
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
        call,
      ) async {
        calls.add(call);
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(
          SystemChannels.platform_views,
          null,
        ),
      );
      final useEager = ValueNotifier(false);
      addTearDown(useEager.dispose);
      var eagerCreated = 0;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 200,
              height: 100,
              child: GestureDetector(
                onVerticalDragStart: (_) {},
                onLongPress: () {},
                child: ValueListenableBuilder<bool>(
                  valueListenable: useEager,
                  builder: (_, eager, _) => UiKitView(
                    viewType: 'webview',
                    layoutDirection: TextDirection.ltr,
                    gestureRecognizers: {
                      if (eager)
                        Factory<EagerGestureRecognizer>(() {
                          eagerCreated++;
                          return EagerGestureRecognizer();
                        }),
                    },
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(calls.map((call) => call.method), ['create']);
      final id = (calls.single.arguments as Map)['id'];
      calls.clear();

      final before = await tester.startGesture(const Offset(50, 50));
      addTearDown(before.removePointer);
      await tester.pump();
      expect(calls, isEmpty);
      useEager.value = true;
      await tester.pump();
      expect(eagerCreated, 1);
      expect(calls.map((call) => (call.method, call.arguments['id'])), [
        ('rejectGesture', id),
      ]);
      calls.clear();
      await before.up();
      await tester.pump();
      expect(calls, isEmpty);

      final after = await tester.startGesture(const Offset(50, 50));
      addTearDown(after.removePointer);
      await tester.pump();
      expect(calls.map((call) => (call.method, call.arguments['id'])), [
        ('acceptGesture', id),
      ]);
      calls.clear();
      await after.up();
      await tester.pump();
      expect(calls, isEmpty);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );
}
