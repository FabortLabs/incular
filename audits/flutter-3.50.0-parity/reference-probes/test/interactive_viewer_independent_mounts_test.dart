import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'one immutable viewer can mount with two independent transforms',
    (tester) async {
      const left = ValueKey('left');
      const right = ValueKey('right');
      const marker = ValueKey('marker');
      final viewer = InteractiveViewer(
        boundaryMargin: const EdgeInsets.all(double.infinity),
        child: const SizedBox.expand(key: marker),
      );

      Widget build({required bool both}) => Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            width: 400,
            height: 200,
            child: Row(
              children: [
                if (both)
                  SizedBox(key: left, width: 200, height: 200, child: viewer),
                SizedBox(key: right, width: 200, height: 200, child: viewer),
              ],
            ),
          ),
        ),
      );

      double extent(Key branch) => tester
          .getRect(
            find.descendant(
              of: find.byKey(branch),
              matching: find.byKey(marker),
            ),
          )
          .width;

      Future<void> wheel(Key branch, double delta) async {
        await tester.sendEventToBinding(
          PointerScrollEvent(
            kind: PointerDeviceKind.mouse,
            position: tester.getCenter(find.byKey(branch)),
            scrollDelta: Offset(0, delta),
          ),
        );
        await tester.pump();
      }

      await tester.pumpWidget(build(both: true));
      expect(extent(left), 200);
      expect(extent(right), 200);
      await wheel(left, -100);
      expect(extent(left), moreOrLessEquals(329.74425414002565));
      expect(extent(right), 200);
      await wheel(right, -200);
      expect(extent(left), moreOrLessEquals(329.74425414002565));
      expect(extent(right), 500);

      await tester.pumpWidget(build(both: false));
      expect(extent(right), 500);
      await wheel(right, 100);
      expect(extent(right), moreOrLessEquals(303.2653298563167));
    },
  );
}
