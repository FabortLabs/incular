import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Painted caret width follows the selected writing run, not the paragraph',
    (tester) async {
      for (final TextDirection direction in TextDirection.values) {
        for (final double width in [1, 2, 5]) {
          final controller = TextEditingController(text: 'ABCאבגDEF');
          final focus = FocusNode();
          addTearDown(controller.dispose);
          addTearDown(focus.dispose);
          final key = GlobalKey<EditableTextState>();
          await tester.pumpWidget(
            Directionality(
              textDirection: direction,
              child: EditableText(
                key: key,
                focusNode: focus,
                controller: controller,
                backgroundCursorColor: const Color(0xff666666),
                cursorColor: const Color(0xffff00ff),
                cursorWidth: width,
                style: const TextStyle(fontSize: 14),
              ),
            ),
          );
          final RenderEditable editor = key.currentState!.renderEditable;
          TextBox box(int index) => editor
              .getBoxesForSelection(
                TextSelection(baseOffset: index, extentOffset: index + 1),
              )
              .single;
          for (final (
                int index,
                TextAffinity affinity,
                int glyphIndex,
                bool leading,
              )
              in [
                (1, TextAffinity.downstream, 1, true),
                (3, TextAffinity.upstream, 2, false),
                (3, TextAffinity.downstream, 3, true),
                (4, TextAffinity.upstream, 3, false),
                (4, TextAffinity.downstream, 4, true),
              ]) {
            final TextBox glyph = box(glyphIndex);
            final double edge = leading ? glyph.start : glyph.end;
            final double x =
                edge - (glyph.direction == TextDirection.rtl ? width : 0);
            expect(
              editor.getLocalRectForCaret(
                TextPosition(offset: index, affinity: affinity),
              ),
              Rect.fromLTWH(x, -1, width, 16),
            );
          }
        }
      }
    },
    variant: const TargetPlatformVariant({TargetPlatform.iOS}),
  );
}
