import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final int maxLines in [1, 2]) {
    testWidgets('Handwriting placeholder inside an RTL run, $maxLines lines', (
      tester,
    ) async {
      const String text = 'אבגדה ואבגדה';
      final controller = TextEditingController(text: text)
        ..selection = const TextSelection.collapsed(offset: 5);
      final focus = FocusNode();
      final key = GlobalKey<EditableTextState>();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);

      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.rtl,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 800,
              child: EditableText(
                key: key,
                focusNode: focus,
                controller: controller,
                backgroundCursorColor: const Color(0xff666666),
                cursorColor: const Color(0xffeeeeee),
                style: const TextStyle(fontSize: 14),
                maxLines: maxLines,
              ),
            ),
          ),
        ),
      );
      await tester.showKeyboard(find.byType(EditableText));
      await tester.pumpAndSettle();
      final RenderEditable render = key.currentState!.renderEditable;
      Rect box(int i) => render
          .getBoxesForSelection(
            TextSelection(baseOffset: i, extentOffset: i + 1),
          )
          .single
          .toRect();
      Rect caret() =>
          render.getLocalRectForCaret(const TextPosition(offset: 5));
      final TextEditingValue original = controller.value;
      final Rect spaceBefore = box(5);
      final Rect suffixBefore = box(6);
      final Rect caretBefore = caret();
      await tester.testTextInput.scribbleInsertPlaceholder();
      await tester.pumpAndSettle();
      final int count = maxLines == 1 ? 1 : 2;
      expect(controller.value, original);
      expect(render.text!.toPlainText(), 'אבגדה${'\uFFFC' * count} ואבגדה');
      expect(caretBefore, const Rect.fromLTWH(725, -1, 2, 16));
      expect(spaceBefore, const Rect.fromLTWH(713, 0, 14, 14));
      expect(suffixBefore, const Rect.fromLTWH(699, 0, 14, 14));
      expect(
        caret(),
        maxLines == 1 ? caretBefore : const Rect.fromLTWH(797, 13, 2, 16),
      );
      expect(
        box(5 + count),
        maxLines == 1
            ? spaceBefore.shift(const Offset(-100, 0))
            : const Rect.fromLTWH(-14, 14, 14, 14),
      );
      expect(
        box(6 + count),
        maxLines == 1
            ? suffixBefore.shift(const Offset(-100, 0))
            : const Rect.fromLTWH(783, 28, 14, 14),
      );
      await tester.testTextInput.scribbleRemovePlaceholder();
      await tester.pumpAndSettle();
      expect(controller.value, original);
      expect(render.text!.toPlainText(), text);
      expect(caret(), caretBefore);
      expect(box(5), spaceBefore);
      expect(box(6), suffixBefore);
    }, variant: const TargetPlatformVariant({TargetPlatform.iOS}));
  }
}
