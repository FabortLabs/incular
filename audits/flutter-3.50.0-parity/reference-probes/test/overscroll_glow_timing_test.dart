import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

List<int> glowAlpha(WidgetTester tester) {
  final painter = tester.renderObject(find.byType(CustomPaint));
  final canvas = TestRecordingCanvas();
  painter.paint(TestRecordingPaintingContext(canvas), Offset.zero);
  return [
    for (final call in canvas.invocations)
      if (call.invocation.memberName == #drawCircle)
        (call.invocation.positionalArguments.last as Paint).color.alpha,
  ];
}

void main() {
  testWidgets('Android glow alpha across the ten slow-drag frames', (
    WidgetTester tester,
  ) async {
    final inputs = <List<Object?>>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: NotificationListener<OverscrollNotification>(
          onNotification: (note) {
            inputs.add([
              note.overscroll,
              note.metrics.viewportDimension,
              note.dragDetails?.sourceTimeStamp?.inMicroseconds,
            ]);
            return false;
          },
          child: const CustomScrollView(
            slivers: [SliverToBoxAdapter(child: SizedBox(height: 2000))],
          ),
        ),
      ),
    );
    await tester.drag(find.byType(Scrollable), const Offset(0, 100));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    final idleGesture = await tester.startGesture(const Offset(200, 200));
    await tester.pump(const Duration(milliseconds: 100));
    await idleGesture.up();
    expect(glowAlpha(tester), isEmpty);

    inputs.clear();
    final drag = await tester.startGesture(const Offset(200, 200));
    final alphas = <int>[];
    for (var index = 0; index < 10; index++) {
      await drag.moveBy(const Offset(0, 5));
      await tester.pump(const Duration(milliseconds: 20));
      final values = glowAlpha(tester);
      alphas.add(values.isEmpty ? 0 : values.single);
    }
    await drag.up();
    expect(alphas, [0, 0, 1, 3, 4, 6, 8, 10, 11, 13]);
    expect(inputs, List.generate(10, (_) => [-5.0, 600.0, 0]));
    expect(glowAlpha(tester), [13]);
    await tester.pumpAndSettle(const Duration(seconds: 1));
    expect(glowAlpha(tester), isEmpty);
  });
}
