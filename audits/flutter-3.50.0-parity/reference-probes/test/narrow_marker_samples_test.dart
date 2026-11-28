import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('an unpaintable marker retains first source cluster hit geometry', (
    tester,
  ) async {
    const style = TextStyle(inherit: false, fontSize: 10, fontFamily: 'Ahem');
    const down = TextAffinity.downstream;
    const up = TextAffinity.upstream;
    for (final (text, maxLines, y, start) in <(String, int?, double, int)>[
      ('XXXXXX', null, 5, 0),
      ('X\nXXXXXX', 2, 15, 2),
    ]) {
      for (final direction in [TextDirection.ltr, TextDirection.rtl]) {
        for (final width in <double>[5, 15]) {
          final painter = TextPainter(
            text: TextSpan(text: text, style: style),
            textDirection: direction,
            maxLines: maxLines,
            ellipsis: 'ee',
          )..layout(maxWidth: width);
          final line = painter.computeLineMetrics().last;
          final left = direction == TextDirection.rtl ? width : 0;
          expect(line.left, closeTo(left, 0.001));
          expect(line.width, 0);
          expect(line.hardBreak, isFalse);
          for (final (x, expected) in <(double, (int, TextAffinity))>[
            (left - 1, (start, down)),
            (left + 4, (start, down)),
            (left + 5, (start + 1, up)),
            (left + 30, (start + 1, up)),
          ]) {
            final result = painter.getPositionForOffset(Offset(x, y));
            expect((result.offset, result.affinity), expected);
          }
          expect(
            painter.getBoxesForSelection(
              TextSelection(baseOffset: start, extentOffset: start + 1),
            ),
            isEmpty,
          );
          painter.dispose();
        }
      }
    }
  });
}
