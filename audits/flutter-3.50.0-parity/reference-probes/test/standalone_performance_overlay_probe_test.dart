import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a standalone performance overlay publishes layout and live options',
    (tester) async {
      final finder = find.byType(PerformanceOverlay);
      await tester.pumpWidget(
        const Align(alignment: Alignment.topLeft, child: PerformanceOverlay()),
      );
      final object = tester.renderObject<RenderPerformanceOverlay>(finder);
      expect(object.optionsMask, 0);
      expect(object.getMinIntrinsicHeight(800), 0);
      expect(object.size, const Size(800, 0));
      await tester.pumpWidget(
        Align(
          alignment: Alignment.topLeft,
          child: PerformanceOverlay.allEnabled(),
        ),
      );
      expect(tester.renderObject(finder), same(object));
      expect(object.optionsMask, 15);
      expect(object.getMinIntrinsicHeight(800), 0);
      expect(object.size, const Size(800, 0));
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpWidget(
        Align(
          alignment: Alignment.topLeft,
          child: PerformanceOverlay.allEnabled(),
        ),
      );
      expect(tester.getSize(finder), const Size(800, 160));
    },
  );
}
