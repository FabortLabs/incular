import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('an oblique fling continues along the x edge through 100ms', (
    WidgetTester tester,
  ) async {
    final controller = TransformationController();
    addTearDown(controller.dispose);
    ScaleEndDetails? end;
    await tester.pumpWidget(
      Center(
        child: InteractiveViewer(
          boundaryMargin: const EdgeInsets.all(50),
          transformationController: controller,
          onInteractionEnd: (details) => end = details,
          child: const SizedBox(width: 200, height: 200),
        ),
      ),
    );
    final corner = tester.getTopLeft(find.byType(SizedBox));
    await tester.flingFrom(corner, const Offset(20, 15), 1000);
    await tester.pump();
    final baseline = controller.value.getTranslation();
    await tester.pump(const Duration(milliseconds: 10));
    final early = controller.value.getTranslation();
    await tester.pump(const Duration(milliseconds: 60));
    final atXEdge = controller.value.getTranslation();
    await tester.pump(const Duration(milliseconds: 30));
    final alongEdge = controller.value.getTranslation();
    await tester.pump(const Duration(milliseconds: 20));
    final atCorner = controller.value.getTranslation();
    // Mantissa and timestamp evidence for the pinned reference.
    debugPrint(
      'VIEWER-FLING velocity=${end!.velocity.pixelsPerSecond} '
      'initial=$baseline 10ms=$early 70ms=$atXEdge 100ms=$alongEdge 120ms=$atCorner',
    );
    expect(baseline.x, 20);
    expect(baseline.y, 15);
    expect(atXEdge.x, moreOrLessEquals(50, epsilon: 1e-9));
    expect(alongEdge.x, moreOrLessEquals(50, epsilon: 1e-9));
    expect(
      end!.velocity.pixelsPerSecond.dx,
      moreOrLessEquals(800, epsilon: 1e-8),
    );
    expect(
      end!.velocity.pixelsPerSecond.dy,
      moreOrLessEquals(600, epsilon: 1e-8),
    );
    expect(early.x, moreOrLessEquals(24.81931322431944));
    expect(early.y, moreOrLessEquals(18.614484918239956));
    expect(atXEdge.y, moreOrLessEquals(37.6474020051958));
    expect(alongEdge.y, moreOrLessEquals(45.45772256280864));
    expect(alongEdge.y, lessThan(50));
    expect(atCorner.y, moreOrLessEquals(50, epsilon: 1e-9));
  });
}
