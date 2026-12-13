import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _TracePainter extends CustomPainter {
  const _TracePainter(this.index, this.trace);

  final int index;
  final List<int> trace;

  @override
  void paint(Canvas canvas, Size size) {
    trace.add(index);
  }

  @override
  bool shouldRepaint(_TracePainter oldDelegate) => false;
}

void main() {
  testWidgets('wheel paints even a subepsilon overlap at its bottom edge', (
    WidgetTester tester,
  ) async {
    final ScrollController controller = ScrollController();
    addTearDown(controller.dispose);
    final List<int> trace = <int>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 100,
            height: 3,
            child: ListWheelScrollView(
              controller: controller,
              itemExtent: 1,
              children: <Widget>[
                for (int i = 0; i < 4; i++)
                  CustomPaint(painter: _TracePainter(i, trace)),
              ],
            ),
          ),
        ),
      ),
    );
    expect(trace, <int>[0, 1]);
    trace.clear();
    controller.jumpTo(0.000005);
    await tester.pump();
    expect(trace, <int>[0, 1, 2]);
    trace.clear();
    controller.jumpTo(0);
    await tester.pump();
    expect(trace, <int>[0, 1]);
  });
}
