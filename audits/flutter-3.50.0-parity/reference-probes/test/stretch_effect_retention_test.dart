import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Stretching the same child keeps its element through both edges',
    (WidgetTester tester) async {
      const key = ValueKey<String>('retained stretch child');
      Widget scene(double strength) => Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: StretchEffect(
            stretchStrength: strength,
            axis: Axis.vertical,
            child: const SizedBox(key: key, width: 100, height: 100),
          ),
        ),
      );
      await tester.pumpWidget(scene(0));
      final child = tester.element(find.byKey(key));
      for (final strength in [0.5, 0.25, -0.5, 0.0]) {
        await tester.pumpWidget(scene(strength));
        expect(tester.element(find.byKey(key)), same(child));
      }
    },
  );
}
