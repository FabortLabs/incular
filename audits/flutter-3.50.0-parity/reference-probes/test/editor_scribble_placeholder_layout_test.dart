import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final int maxLines in [1, 2]) {
    testWidgets(
      'Scribble reserves layout space while leaving the editing value untouched, $maxLines lines',
      (tester) async {
        const String text = 'Lorem ipsum dolor sit amet';
        final controller = TextEditingController(text: text);
        final focus = FocusNode();
        addTearDown(controller.dispose);
        addTearDown(focus.dispose);
        controller.selection = const TextSelection.collapsed(offset: 5);
        final key = GlobalKey<EditableTextState>();
        Future<void> mount({required bool enabled}) async {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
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
                    stylusHandwritingEnabled: enabled,
                    maxLines: maxLines,
                  ),
                ),
              ),
            ),
          );
          await tester.showKeyboard(find.byType(EditableText));
          await tester.pumpAndSettle();
        }

        await mount(enabled: true);
        final RenderEditable render = key.currentState!.renderEditable;
        Rect box(int i) => render
            .getBoxesForSelection(TextSelection(baseOffset: i, extentOffset: i + 1))
            .single
            .toRect();
        final TextEditingValue original = controller.value;
        final Rect caretBefore = render.getLocalRectForCaret(const TextPosition(offset: 5));
        final Rect suffixBefore = box(6);
        await tester.testTextInput.scribbleInsertPlaceholder();
        await tester.pumpAndSettle();
        expect(controller.value, original);
        final int count = maxLines == 1 ? 1 : 2;
        expect(render.text!.toPlainText(), 'Lorem${'\uFFFC' * count} ipsum dolor sit amet');
        final Rect caretAfter = render.getLocalRectForCaret(const TextPosition(offset: 5));
        final Rect suffixAfter = box(6 + count);
        expect(
          box(5 + count),
          maxLines == 1
              ? const Rect.fromLTWH(170, 0, 14, 14)
              : const Rect.fromLTWH(800, 14, 14, 14),
        );
        expect(suffixBefore, const Rect.fromLTWH(84, 0, 14, 14));
        expect(caretBefore, const Rect.fromLTWH(70, -1, 2, 16));
        expect(
          suffixAfter,
          maxLines == 1 ? const Rect.fromLTWH(184, 0, 14, 14) : const Rect.fromLTWH(0, 28, 14, 14),
        );
        expect(caretAfter, maxLines == 1 ? caretBefore : const Rect.fromLTWH(0, 13, 2, 16));
        await tester.testTextInput.scribbleRemovePlaceholder();
        await tester.pumpAndSettle();
        expect(render.text!.toPlainText(), text);
        expect(box(6), suffixBefore);
        expect(controller.value, original);

        await mount(enabled: false);
        await tester.testTextInput.scribbleInsertPlaceholder();
        await tester.pumpAndSettle();
        expect(render.text!.toPlainText(), text);
        expect(box(6), suffixBefore);
        expect(controller.value, original);
      },
      variant: const TargetPlatformVariant({TargetPlatform.iOS}),
    );
  }
}
