import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'unscoped text resolves the same metrics as the explicit default',
    (WidgetTester tester) async {
      TextHeightBehavior? inherited = const TextHeightBehavior(
        applyHeightToFirstAscent: false,
      );
      Widget scene(String value, TextHeightBehavior? specified) =>
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: Builder(
                builder: (context) {
                  inherited = DefaultTextHeightBehavior.maybeOf(context);
                  return Baseline(
                    baseline: 100,
                    baselineType: TextBaseline.alphabetic,
                    child: Text(
                      value,
                      textHeightBehavior: specified,
                      style: const TextStyle(
                        fontFamily: 'Ahem',
                        fontSize: 10,
                        height: 3,
                        leadingDistribution: TextLeadingDistribution.even,
                      ),
                    ),
                  );
                },
              ),
            ),
          );
      for (final (value, full, trimmed) in [
        ('Hello', 30.0, 10.0),
        ('Hello\nHi', 60.0, 40.0),
      ]) {
        double? unscopedWidth;
        for (final (specified, height, baseline) in [
          (null, full, 18.0),
          (const TextHeightBehavior(), full, 18.0),
          (
            const TextHeightBehavior(
              applyHeightToFirstAscent: false,
              applyHeightToLastDescent: false,
            ),
            trimmed,
            8.0,
          ),
        ]) {
          await tester.pumpWidget(scene(value, specified));
          final rich = find.byType(RichText);
          final paragraph = tester.renderObject<RenderParagraph>(rich);
          expect(inherited, isNull);
          expect(tester.widget<RichText>(rich).textHeightBehavior, specified);
          // The pinned engine slightly quantizes the shaped Ahem advance.
          unscopedWidth ??= paragraph.size.width;
          expect(paragraph.size.width, unscopedWidth);
          expect(paragraph.size.width, closeTo(50, 0.0001));
          expect(paragraph.size.height, height);
          final baselineTop = tester.getTopLeft(find.byType(Baseline)).dy;
          expect(tester.getTopLeft(rich).dy - baselineTop, 100 - baseline);
        }
      }
    },
  );
}
