import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Retained glyph bounds stay inside the hyphenated aligned paragraph', (tester) async {
    for (final align in [TextAlign.left, TextAlign.right, TextAlign.center]) {
      for (final direction in [TextDirection.ltr, TextDirection.rtl]) {
        for (final policy in [Hyphens.hidden, Hyphens.manual]) {
          await tester.pumpWidget(
            Center(
              child: SizedBox(
                width: 49,
                child: Center(
                  child: Text(
                    'abc\u00adde',
                    style: const TextStyle(fontSize: 10),
                    textDirection: direction,
                    textAlign: align,
                    textWidthBasis: TextWidthBasis.longestLine,
                    hyphens: policy,
                  ),
                ),
              ),
            ),
          );
          final paragraph = tester.renderObject<RenderParagraph>(find.byType(RichText));
          final head = paragraph.getBoxesForSelection(
            const TextSelection(baseOffset: 0, extentOffset: 3),
          );
          final tail = paragraph.getBoxesForSelection(
            const TextSelection(baseOffset: 4, extentOffset: 6),
          );
          final width = policy == Hyphens.manual ? 40.0 : 30.0;
          final fraction = switch (align) {
            TextAlign.right => 1.0,
            TextAlign.center => 0.5,
            _ => 0.0,
          };
          final x = (width - 20) * fraction;
          expect(paragraph.size, Size(width, 20));
          expect(head, const [ui.TextBox.fromLTRBD(0, 0, 30, 10, TextDirection.ltr)]);
          expect(tail, [ui.TextBox.fromLTRBD(x, 10, x + 20, 20, TextDirection.ltr)]);
        }
      }
    }
  });
}
