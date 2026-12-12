import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'An unbounded variable-extent list defers only the fast jump at 3x',
    (tester) async {
      tester.view.devicePixelRatio = 3;
      tester.view.physicalSize = const Size(2400, 1800);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final controller = ScrollController();
      addTearDown(controller.dispose);
      final built = <(int, bool)>[];
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: ListView.builder(
            controller: controller,
            itemBuilder: (context, index) {
              built.add((
                index,
                Scrollable.recommendDeferredLoadingForContext(context),
              ));
              return const SizedBox(height: 500);
            },
          ),
        ),
      );
      expect(built, [(0, false), (1, false)]);
      built.clear();

      controller.jumpTo(50000);
      await tester.pump();
      expect(controller.offset, 50000);
      expect(built, [for (var index = 2; index <= 101; index++) (index, true)]);
      built.clear();

      controller.jumpTo(51000);
      await tester.pump();
      expect(controller.offset, 51000);
      expect(built, [(102, false), (103, false)]);
    },
  );
}
