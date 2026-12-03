import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final list in [false, true]) {
    testWidgets(
      '${list ? 'list' : 'single-child'} ballistic position follows a reduced range',
      (tester) async {
        final controller = ScrollController();
        addTearDown(controller.dispose);
        final bracket = <String>[];
        const clip = ValueKey('clip');
        Widget scene(bool reduced) {
          final view = list
              ? ListView.builder(
                  controller: controller,
                  dragStartBehavior: DragStartBehavior.down,
                  itemExtent: 40,
                  itemCount: reduced ? 3 : 10,
                  itemBuilder: (_, i) => ColoredBox(
                    key: ValueKey(i),
                    color: const Color(0xffffffff),
                  ),
                )
              : SingleChildScrollView(
                  controller: controller,
                  dragStartBehavior: DragStartBehavior.down,
                  child: SizedBox(height: reduced ? 120 : 300),
                );
          return Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: SizedBox(
                width: 200,
                height: 100,
                key: clip,
                child: NotificationListener<ScrollNotification>(
                  onNotification: (notice) {
                    if (notice is ScrollStartNotification) bracket.add('start');
                    if (notice is ScrollEndNotification) bracket.add('end');
                    return false;
                  },
                  child: ScrollConfiguration(
                    behavior: const ScrollBehavior().copyWith(
                      physics: const ClampingScrollPhysics(
                        parent: RangeMaintainingScrollPhysics(),
                      ),
                      scrollbars: false,
                      overscroll: false,
                    ),
                    child: view,
                  ),
                ),
              ),
            ),
          );
        }

        await tester.pumpWidget(scene(false));
        final top = tester.getTopLeft(find.byKey(clip));
        final finger = await tester.startGesture(top + const Offset(50, 70));
        await finger.moveBy(
          const Offset(0, -20),
          timeStamp: const Duration(milliseconds: 10),
        );
        await finger.moveBy(
          const Offset(0, -20),
          timeStamp: const Duration(milliseconds: 20),
        );
        await finger.up(timeStamp: const Duration(milliseconds: 30));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 16));
        final flung = controller.offset;
        expect(flung, greaterThan(40));
        expect(bracket, ['start']);
        await tester.pumpWidget(scene(true));
        expect(controller.position.maxScrollExtent, 20);
        if (list) {
          expect(controller.offset, closeTo(flung, 0.001));
          expect(controller.position.isScrollingNotifier.value, isTrue);
        } else {
          // The box viewport corrects its own pixels before applying the extent.
          expect(controller.offset, 20);
        }
        final samples = [controller.offset];
        for (final millis in [16, 16, 100, 100, 1000]) {
          await tester.pump(Duration(milliseconds: millis));
          samples.add(controller.offset);
        }
        printOnFailure('offset samples: $samples');
        if (list) {
          expect(samples[1], lessThan(samples.first));
          expect(samples[1], greaterThan(20));
          expect(samples.first, greaterThan(samples[3]));
        } else {
          expect(samples, everyElement(20.0));
        }
        expect(samples.last, 20);
        expect(controller.position.isScrollingNotifier.value, isFalse);
        expect(bracket, ['start', 'end']);
      },
    );
  }
}
