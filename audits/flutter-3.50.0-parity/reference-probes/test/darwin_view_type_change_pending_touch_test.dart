import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Replacing a UIKit factory partitions an old held touch from the new view',
    (tester) async {
      final calls = <(String, int)>[];
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
        call,
      ) async {
        final id = call.method == 'dispose'
            ? call.arguments as int
            : call.arguments['id'] as int;
        calls.add((call.method, id));
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(
          SystemChannels.platform_views,
          null,
        ),
      );
      final factory = ValueNotifier('webview');
      addTearDown(factory.dispose);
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
                child: ValueListenableBuilder<String>(
                  valueListenable: factory,
                  builder: (_, id, _) => UiKitView(
                    viewType: id,
                    layoutDirection: TextDirection.ltr,
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(calls.single.$1, 'create');
      final oldId = calls.single.$2;
      calls.clear();
      final before = await tester.startGesture(const Offset(50, 50));
      addTearDown(before.removePointer);
      await tester.pump();
      expect(calls, isEmpty);

      factory.value = 'map';
      await tester.pumpAndSettle();
      final newId = calls.singleWhere((call) => call.$1 == 'create').$2;
      expect(newId, isNot(oldId));
      expect(calls, [
        ('dispose', oldId),
        ('create', newId),
        ('rejectGesture', oldId),
      ]);
      calls.clear();
      await before.up();
      await tester.pumpAndSettle();
      expect(calls, isEmpty);

      final after = await tester.startGesture(const Offset(50, 50));
      addTearDown(after.removePointer);
      await tester.pump();
      expect(calls, isEmpty);
      await after.up();
      await tester.pumpAndSettle();
      expect(calls, [('acceptGesture', newId)]);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );
}
