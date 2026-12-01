import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'unchanged implicit scrolling keeps the cached page and running drive',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(400, 200);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final controller = PageController();
      final starts = <double>[];
      final ends = <double>[];
      addTearDown(controller.dispose);
      const next = ValueKey('next');
      Widget scene() => Directionality(
        textDirection: TextDirection.ltr,
        child: NotificationListener<ScrollNotification>(
          onNotification: (note) {
            if (note is ScrollStartNotification)
              starts.add(note.metrics.pixels);
            if (note is ScrollEndNotification) ends.add(note.metrics.pixels);
            return false;
          },
          child: PageView(
            controller: controller,
            allowImplicitScrolling: true,
            children: const [
              SizedBox.expand(),
              SizedBox.expand(key: next),
            ],
          ),
        ),
      );

      await tester.pumpWidget(scene());
      final position = controller.position;
      final physics = position.physics;
      final finder = find.byKey(next, skipOffstage: false);
      final cached = tester.element(finder);
      await tester.pumpWidget(scene());
      expect(controller.position, same(position));
      expect(controller.position.physics, same(physics));

      var completed = false;
      controller
          .animateToPage(
            1,
            duration: const Duration(seconds: 1),
            curve: Curves.linear,
          )
          .then((_) => completed = true);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 250));
      expect(controller.offset, 100);
      await tester.pumpWidget(scene());
      expect(controller.position, same(position));
      expect(controller.position.physics, same(physics));
      expect(tester.element(finder), same(cached));
      expect(controller.offset, 100);
      expect(completed, isFalse);
      await tester.pump(const Duration(milliseconds: 250));
      expect(controller.offset, 200);
      await tester.pump(const Duration(milliseconds: 500));
      expect(controller.page, 1);
      await tester.pump(const Duration(milliseconds: 1));
      expect(completed, isTrue);
      expect(starts, [0]);
      expect(ends, [400]);
    },
  );
}
