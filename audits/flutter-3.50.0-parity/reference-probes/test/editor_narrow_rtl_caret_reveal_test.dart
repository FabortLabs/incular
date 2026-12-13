import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final bool useController in [true, false]) {
    testWidgets(
      'The caret is visible at either end of a narrow RTL editor, controlled: $useController',
      (tester) async {
        const String text = 'אבגדהואבגדהו';
        final controller = TextEditingController(text: text)
          ..selection = const TextSelection.collapsed(offset: 0);
        final scroll = ScrollController();
        ScrollController? attachment = useController ? scroll : null;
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
                  scrollController: attachment,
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
          if (useController) {
            expect(scroll.offset, pixels);
          }
        }
        if (useController) {
          scroll.jumpTo(100);
          await tester.pumpAndSettle();
          expect(scroll.offset, 100);
          expect(
            render.getLocalRectForCaret(const TextPosition(offset: 0)).left,
            66,
          );
          final replacement = ScrollController(initialScrollOffset: 17);
          addTearDown(replacement.dispose);
          for (final ScrollController? next in [replacement, null, scroll]) {
            attachment = next;
            await mount(41);
            await tester.pumpAndSettle();
            expect(key.currentState!.renderEditable, same(render));
            expect(focus.hasPrimaryFocus, isTrue);
            expect(scroll.hasClients, identical(next, scroll));
            expect(replacement.hasClients, identical(next, replacement));
            if (next != null) {
              expect(next.offset, 100);
            }
            expect(
              render.getLocalRectForCaret(const TextPosition(offset: 0)).left,
              66,
            );
          }
          editor.bringIntoView(const TextPosition(offset: 0));
          await tester.pumpAndSettle();
          expect(scroll.offset, 127);
          expect(
            render.getLocalRectForCaret(const TextPosition(offset: 0)).left,
            39,
          );
          expect(focus.hasPrimaryFocus, isTrue);
        }
      },
      variant: const TargetPlatformVariant({TargetPlatform.iOS}),
    );
  }

  testWidgets('A host edit reveals a hidden caret using its full width', (
    tester,
  ) async {
    for (final bool showCursor in [false, true]) {
      const String original = 'אבגדהואבגדהו';
      final controller = TextEditingController(text: original)
        ..selection = const TextSelection.collapsed(offset: original.length);
      final scroll = ScrollController();
      final focus = FocusNode();
      final key = GlobalKey<EditableTextState>();
      addTearDown(controller.dispose);
      addTearDown(scroll.dispose);
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.rtl,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 60,
              child: EditableText(
                key: key,
                focusNode: focus,
                controller: controller,
                scrollController: scroll,
                showCursor: showCursor,
                backgroundCursorColor: const Color(0xff666666),
                cursorColor: const Color(0xffff0000),
                style: const TextStyle(fontSize: 14),
              ),
            ),
          ),
        ),
      );
      await tester.showKeyboard(find.byType(EditableText));
      final EditableTextState editor = key.currentState!;
      editor.bringIntoView(const TextPosition(offset: original.length));
      await tester.pumpAndSettle();
      expect(scroll.offset, 0);

      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: '${original}א',
          selection: TextSelection.collapsed(offset: 0),
        ),
      );
      await tester.pumpAndSettle();
      expect(controller.text, '${original}א');
      expect(scroll.offset, 122);
      expect(
        editor.renderEditable
            .getLocalRectForCaret(const TextPosition(offset: 0))
            .left,
        58,
      );
      expect(focus.hasPrimaryFocus, isTrue);
    }
  }, variant: const TargetPlatformVariant({TargetPlatform.iOS}));
}
