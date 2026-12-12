import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Longest line does not clip unpainted trailing spaces', (tester) async {
    for (final direction in [TextDirection.ltr, TextDirection.rtl]) {
      await tester.pumpWidget(
        Center(
          child: SizedBox(
            width: 200,
            child: Center(
              child: Text(
                'Hi   ',
                textDirection: direction,
                softWrap: false,
                overflow: TextOverflow.fade,
                textWidthBasis: TextWidthBasis.longestLine,
              ),
            ),
          ),
        ),
      );
      final text = find.byType(Text);
      expect(tester.getSize(text), const Size(28, 14));
      expect(text, isNot(paints..clipRect()));
      expect(
        tester
            .renderObject<RenderParagraph>(find.byType(RichText))
            .getBoxesForSelection(const TextSelection(baseOffset: 0, extentOffset: 2))
            .single
            .right,
        28,
      );
    }
  });
}
