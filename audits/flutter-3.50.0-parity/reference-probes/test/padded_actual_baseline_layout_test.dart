import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('the measured padded text moves around an unchanged baseline', (
    WidgetTester tester,
  ) async {
    const padded = ValueKey('padded');
    const glyph = ValueKey('glyph');
    // Keep the same root and child keys through the actual inset update.
    Widget scene(double value) => Directionality(
      textDirection: TextDirection.ltr,
      child: Align(
        alignment: Alignment.topLeft,
        child: Baseline(
          baseline: 75,
          baselineType: TextBaseline.alphabetic,
          child: Padding(
            key: padded,
            padding: EdgeInsets.all(value),
            child: const Text(
              'X',
              key: glyph,
              style: TextStyle(fontFamily: 'Ahem', fontSize: 10, height: 1),
            ),
          ),
        ),
      ),
    );
    Object? retained;
    for (final inset in [10.0, 16.0]) {
      await tester.pumpWidget(scene(inset));
      final box = find.byKey(padded);
      retained ??= tester.renderObject(box);
      expect(tester.renderObject(box), same(retained));
      expect(tester.getSize(box).width, closeTo(10 + 2 * inset, 0.0001));
      expect(tester.getSize(box).height, 10 + 2 * inset);
      expect(tester.getTopLeft(box), Offset(0, 67 - inset));
      expect(tester.getTopLeft(find.byKey(glyph)), Offset(inset, 67));
    }
  });
}
