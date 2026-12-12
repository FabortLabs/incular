import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Overscroll confirmation controls painting independently of color alpha',
    (WidgetTester tester) async {
      Future<List<Color>> drag(int alpha, {bool veto = false}) async {
        final notifications = <bool>[];
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: ScrollConfiguration(
              behavior: const ScrollBehavior().copyWith(overscroll: false),
              child: NotificationListener<OverscrollIndicatorNotification>(
                onNotification: (event) {
                  notifications.add(event.leading);
                  if (veto) event.disallowIndicator();
                  return false;
                },
                child: GlowingOverscrollIndicator(
                  axisDirection: AxisDirection.down,
                  color: Color.fromARGB(alpha, 12, 34, 56),
                  child: const CustomScrollView(
                    slivers: [
                      SliverToBoxAdapter(child: SizedBox(height: 2000)),
                    ],
                  ),
                ),
              ),
            ),
          ),
        );
        final gesture = await tester.startGesture(const Offset(400, 200));
        for (var index = 0; index < 10; index++) {
          await gesture.moveBy(const Offset(0, 10));
          await tester.pump(const Duration(milliseconds: 20));
        }
        await gesture.up();
        final canvas = TestRecordingCanvas();
        tester
            .renderObject(find.byType(CustomPaint))
            .paint(TestRecordingPaintingContext(canvas), Offset.zero);
        final colors = [
          for (final call in canvas.invocations)
            if (call.invocation.memberName == #drawCircle)
              (call.invocation.positionalArguments.last as Paint).color,
        ];
        expect(notifications, List.filled(10, true));
        await tester.pumpWidget(const SizedBox());
        return colors;
      }

      final opaque = await drag(255);
      expect(opaque.single.alpha, greaterThan(13));
      expect(await drag(13), opaque);
      expect(await drag(13, veto: true), isEmpty);
    },
  );
}
