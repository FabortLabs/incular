import 'dart:ui' show PlaceholderAlignment;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const style = TextStyle(inherit: false, fontSize: 10, fontFamily: 'Ahem');

  testWidgets('text painter intrinsic widths come from shaped break opportunities', (tester) async {
    final cases = <(String, int?, double, double)>[
      ('X X X', null, 10, 50),
      ('X X X', 1, 50, 50),
      ('X X XXXX', 2, 40, 80),
      ('X X XXXX XX', 2, 40, 110),
      ('XXXXXXXX XXXX XX X', 2, 80, 180),
      ('X XX XXXX XXXXXXXX', 2, 80, 180),
      ('XX  ', null, 20, 40),
      ('', null, 0, 0),
      ('XX\nXXX X', null, 30, 50),
    ];
    for (final (text, lines, min, max) in cases) {
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: TextDirection.ltr,
        maxLines: lines,
      )..layout();
      expect(painter.minIntrinsicWidth, closeTo(min, 0.001));
      expect(painter.maxIntrinsicWidth, closeTo(max, 0.001));
      if (lines != 2) {
        painter.layout(minWidth: 20, maxWidth: 35);
        expect(painter.minIntrinsicWidth, closeTo(min, 0.001));
        expect(painter.maxIntrinsicWidth, closeTo(max, 0.001));
      }
      painter.dispose();
    }
  });

  testWidgets('inline box advance contributes to both intrinsic widths', (tester) async {
    final painter = TextPainter(
      text: const TextSpan(
        style: style,
        children: [
          TextSpan(text: 'X '),
          WidgetSpan(child: SizedBox(width: 120, height: 40)),
          TextSpan(text: ' X'),
        ],
      ),
      textDirection: TextDirection.ltr,
    );
    painter.setPlaceholderDimensions([
      const PlaceholderDimensions(
        size: Size(120, 40),
        alignment: PlaceholderAlignment.bottom,
      ),
    ]);
    painter.layout();
    expect(painter.minIntrinsicWidth, closeTo(120, 0.001));
    expect(painter.maxIntrinsicWidth, closeTo(160, 0.001));
    painter.dispose();
  });
}
