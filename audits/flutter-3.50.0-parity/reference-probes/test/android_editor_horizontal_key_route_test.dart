import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Android editor offers horizontal key to app before editing',
    (WidgetTester tester) async {
      final focus = FocusNode();
      final controller = TextEditingController.fromValue(
        const TextEditingValue(
          text: 'abcdefghijklmnop',
          selection: TextSelection(baseOffset: 4, extentOffset: 10),
        ),
      );
      addTearDown(focus.dispose);
      addTearDown(controller.dispose);
      var handled = false;
      var keyDowns = 0;
      await tester.pumpWidget(
        DefaultTextEditingShortcuts(
          child: MediaQuery(
            data: const MediaQueryData(),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: Focus(
                onKeyEvent: (_, KeyEvent event) {
                  if (event is! KeyDownEvent ||
                      event.logicalKey != LogicalKeyboardKey.arrowLeft) {
                    return KeyEventResult.ignored;
                  }
                  keyDowns++;
                  return handled
                      ? KeyEventResult.handled
                      : KeyEventResult.ignored;
                },
                child: EditableText(
                  focusNode: focus,
                  controller: controller,
                  style: const TextStyle(color: Color(0xff000000)),
                  cursorColor: const Color(0xff000000),
                  backgroundCursorColor: const Color(0xffffffff),
                  autofocus: true,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      // Autofocus can install its own initial caret. Set the range after focus.
      const range = TextSelection(baseOffset: 4, extentOffset: 10);
      controller.selection = range;
      await tester.pump();
      handled = true;
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      await tester.pump();
      expect(keyDowns, 1);
      expect(controller.selection, range);

      handled = false;
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      await tester.pump();
      expect(keyDowns, 2);
      expect(controller.selection, const TextSelection.collapsed(offset: 4));
      expect(controller.text, 'abcdefghijklmnop');
      expect(focus.hasPrimaryFocus, isTrue);
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{
      TargetPlatform.android,
    }),
  );
}
