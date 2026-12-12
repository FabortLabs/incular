import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('blank lines contribute zero-width selection boxes in both directions', () {
    for (final direction in [TextDirection.ltr, TextDirection.rtl]) {
      final painter = TextPainter(
        text: const TextSpan(text: '\n\nworld', style: TextStyle(fontSize: 14)),
        textDirection: direction,
      )..layout(maxWidth: 800);
      addTearDown(painter.dispose);
      final x = direction == TextDirection.ltr ? 0.0 : 70.0;
      expect(painter.getBoxesForSelection(const TextSelection(baseOffset: 0, extentOffset: 2)), [
        ui.TextBox.fromLTRBD(x, 0, x, 14, direction),
        ui.TextBox.fromLTRBD(x, 14, x, 28, direction),
      ]);
    }
  });

  test('a blank line below selected text retains its own height', () {
    final painter = TextPainter(
      text: const TextSpan(text: 'onscreen\n\nworld', style: TextStyle(fontSize: 14)),
      textDirection: TextDirection.ltr,
    )..layout(maxWidth: 800);
    addTearDown(painter.dispose);
    expect(
      painter.getBoxesForSelection(const TextSelection(baseOffset: 0, extentOffset: 10)),
      const [
        ui.TextBox.fromLTRBD(0, 0, 112, 14, TextDirection.ltr),
        ui.TextBox.fromLTRBD(0, 14, 0, 28, TextDirection.ltr),
      ],
    );
  });
}
