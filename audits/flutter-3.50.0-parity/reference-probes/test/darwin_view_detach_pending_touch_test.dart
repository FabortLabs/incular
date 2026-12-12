import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final competingParent in [false, true]) {
    testWidgets(
      'Removing UIKit with an active press, competing parent=$competingParent',
      (tester) async {
        final methods = <String>[];
        final messenger =
            TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
        messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
          call,
        ) async {
          methods.add(call.method);
          return null;
        });
        addTearDown(
          () => messenger.setMockMethodCallHandler(
            SystemChannels.platform_views,
            null,
          ),
        );
        final show = ValueNotifier<bool>(true);
        addTearDown(show.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 200,
                height: 100,
                child: ValueListenableBuilder<bool>(
                  valueListenable: show,
                  builder: (_, visible, _) {
                    if (!visible) {
                      return const SizedBox.expand();
                    }
                    const view = UiKitView(
                      viewType: 'webview',
                      layoutDirection: TextDirection.ltr,
                    );
                    return competingParent
                        ? GestureDetector(
                            onVerticalDragStart: (_) {},
                            onLongPress: () {},
                            child: view,
                          )
                        : view;
                  },
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(methods, ['create']);
        methods.clear();

        final gesture = await tester.startGesture(const Offset(50, 50));
        addTearDown(gesture.removePointer);
        await tester.pump();
        expect(methods, competingParent ? [] : ['acceptGesture']);
        methods.clear();

        show.value = false;
        await tester.pumpAndSettle();
        expect(
          methods,
          competingParent ? ['rejectGesture', 'dispose'] : ['dispose'],
        );
        methods.clear();
        await gesture.up();
        await tester.pumpAndSettle();
        expect(methods, isEmpty);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );
  }
}
