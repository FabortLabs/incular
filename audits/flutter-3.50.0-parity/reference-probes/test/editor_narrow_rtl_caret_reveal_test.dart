import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('The caret is visible at either end of a narrow RTL editor', (
    tester,
  ) async {
    const String text = 'אבגדהואבגדהו';
    final controller = TextEditingController(text: text)
      ..selection = const TextSelection.collapsed(offset: 0);
    final scroll = ScrollController();
    final focus = FocusNode();
    final key = GlobalKey<EditableTextState>();
    addTearDown(controller.dispose);
    addTearDown(scroll.dispose);
    addTearDown(focus.dispose);
    Future<void> mount(double width) => tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.rtl,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: width,
            child: EditableText(
              key: key,
              focusNode: focus,
              controller: controller,
              scrollController: scroll,
              backgroundCursorColor: const Color(0xff666666),
              cursorColor: const Color(0xffff0000),
              style: const TextStyle(fontSize: 14),
            ),
          ),
        ),
      ),
    );
    await mount(60);
    await tester.showKeyboard(find.byType(EditableText));
    await tester.pumpAndSettle();
    final EditableTextState editor = key.currentState!;
    final RenderEditable render = editor.renderEditable;
    for (final (double width, int index, double x, double pixels) in [
      (60.0, 0, 58.0, 108.0),
      (60.0, text.length, 0.0, 0.0),
      (41.0, text.length, 0.0, 0.0),
      (41.0, 0, 39.0, 127.0),
    ]) {
      await mount(width);
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(offset: index),
        ),
      );
      await tester.pumpAndSettle();
      editor.bringIntoView(TextPosition(offset: index));
      await tester.pumpAndSettle();
      expect(focus.hasPrimaryFocus, isTrue);
      expect(key.currentState!.renderEditable, same(render));
      expect(controller.selection, TextSelection.collapsed(offset: index));
      final Rect caret = render.getLocalRectForCaret(
        TextPosition(offset: index),
      );
      expect(caret, Rect.fromLTWH(x, -1, 2, 16));
      expect(scroll.offset, pixels);
      expect(caret.left, greaterThanOrEqualTo(0));
      expect(caret.right, lessThanOrEqualTo(width));
    }
  }, variant: const TargetPlatformVariant({TargetPlatform.iOS}));
}
