import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const style = TextStyle(inherit: false, fontSize: 10, fontFamily: 'Ahem');
  TextPainter paintAt(TextDirection direction, double width) => TextPainter(
    text: const TextSpan(text: 'XXXXXX', style: style),
    textDirection: direction,
    ellipsis: 'ee',
  )..layout(maxWidth: width);

  testWidgets('fitted marker hits return only retained source offsets', (
    tester,
  ) async {
    const down = TextAffinity.downstream;
    const up = TextAffinity.upstream;
    for (final (direction, expected) in [
      (TextDirection.ltr, [(0, down), (0, down), (1, up), (1, down), (1, down), (1, down), (1, down)]),
      (TextDirection.rtl, [(0, down), (0, down), (0, down), (1, up), (1, up), (1, up), (1, up)]),
    ]) {
      final painter = paintAt(direction, 35);
      expect(painter.computeLineMetrics().single.hardBreak, isTrue);
      final actual = <(int, TextAffinity)>[];
      for (final x in <double>[-1, 0, 5, 12, 24, 32, 40]) {
        final position = painter.getPositionForOffset(Offset(x, 5));
        actual.add((position.offset, position.affinity));
      }
      expect(actual, expected);
      painter.dispose();
    }
  });

  testWidgets('a marker wider than the line keeps a soft empty line', (
    tester,
  ) async {
    for (final width in <double>[5, 15]) {
      final painter = paintAt(TextDirection.ltr, width);
      final line = painter.computeLineMetrics().single;
      expect(painter.didExceedMaxLines, isTrue);
      expect(line.width, 0);
      expect(line.hardBreak, isFalse);
      painter.dispose();
    }
  });
}
