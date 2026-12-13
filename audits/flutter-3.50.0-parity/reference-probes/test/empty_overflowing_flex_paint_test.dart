import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _TracePainter extends CustomPainter {
  const _TracePainter(this.onPaint);

  final VoidCallback onPaint;

  @override
  void paint(Canvas canvas, Size size) => onPaint();

  @override
  bool shouldRepaint(covariant _TracePainter oldDelegate) => false;
}

void main() {
  testWidgets(
    'an overflowing empty Flex preserves layout but never paints its child',
    (WidgetTester tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = Size.zero;
      addTearDown(tester.view.reset);
      final List<Size> painted = <Size>[];
      final Key child = UniqueKey();
      Widget scene() => Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: Flex(
            direction: Axis.horizontal,
            children: <Widget>[
              SizedBox(
                width: 400,
                height: 400,
                key: child,
                child: CustomPaint(
                  painter: _TracePainter(() {
                    painted.add(tester.getSize(find.byKey(child)));
                  }),
                ),
              ),
            ],
          ),
        ),
      );

      await tester.pumpWidget(scene());
      expect(tester.getSize(find.byType(Flex)), Size.zero);
      expect(tester.getSize(find.byKey(child)), const Size(400, 0));
      expect(painted, isEmpty);
      expect(tester.takeException(), isNull);

      tester.view.physicalSize = const Size(800, 600);
      await tester.pump();
      expect(painted, <Size>[const Size(400, 400)]);

      tester.view.physicalSize = Size.zero;
      await tester.pump();
      expect(tester.getSize(find.byType(Flex)), Size.zero);
      expect(tester.getSize(find.byKey(child)), const Size(400, 0));
      expect(painted, <Size>[const Size(400, 400)]);
      expect(tester.takeException(), isNull);
    },
  );
}
