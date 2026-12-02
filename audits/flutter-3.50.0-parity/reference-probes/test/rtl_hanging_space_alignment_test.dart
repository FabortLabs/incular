import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Right and center alignment retain RTL hanging-space coordinates',
    (tester) async {
      for (final softWrap in [false, true]) {
        for (final (align, left) in [
          (TextAlign.start, 20.0),
          (TextAlign.left, 0.0),
          (TextAlign.right, 20.0),
          (TextAlign.center, 10.0),
        ]) {
          for (final space in [false, true]) {
            final text = space ? 'A A ' : 'A A';
            await tester.pumpWidget(
              Directionality(
                textDirection: TextDirection.rtl,
                child: Align(
                  alignment: Alignment.topLeft,
                  child: SizedBox(
                    width: 120,
                    height: 60,
                    child: Align(
                      alignment: Alignment.topLeft,
                      child: Text(
                        text,
                        softWrap: softWrap,
                        textAlign: align,
                        style: const TextStyle(
                          fontFamily: 'Ahem',
                          fontSize: 20,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            );
            final paragraph = tester.renderObject<RenderParagraph>(
              find.text(text),
            );
            expect(paragraph.size.width, closeTo(space ? 80 : 60, 0.001));
            expect(paragraph.size.height, closeTo(20, 0.001));
            final label = 'softWrap=$softWrap, align=$align, space=$space';
            final visible = paragraph
                .getBoxesForSelection(
                  const TextSelection(baseOffset: 0, extentOffset: 3),
                )
                .single;
            final start = space ? left : 0.0;
            expect(visible.left, closeTo(start, 0.001), reason: label);
            expect(visible.right, closeTo(start + 60, 0.001), reason: label);
            if (space) {
              final trailing = paragraph
                  .getBoxesForSelection(
                    const TextSelection(baseOffset: 3, extentOffset: 4),
                  )
                  .single;
              expect(trailing.left, closeTo(start - 20, 0.001), reason: label);
              expect(trailing.right, closeTo(start, 0.001), reason: label);
            }
          }
        }
      }
    },
  );
}
