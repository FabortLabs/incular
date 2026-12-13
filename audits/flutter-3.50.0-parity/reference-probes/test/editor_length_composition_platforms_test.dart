import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'mounted length policy follows the target during CJK composition and middle replacement',
    (tester) async {
      final controller = TextEditingController();
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      final key = GlobalKey<EditableTextState>();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: EditableText(
            key: key,
            autofocus: true,
            controller: controller,
            focusNode: focus,
            backgroundCursorColor: const Color(0xff333333),
            cursorColor: const Color(0xffeeeeee),
            style: const TextStyle(fontSize: 14),
            inputFormatters: [LengthLimitingTextInputFormatter(5)],
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(focus.hasFocus, isTrue);
      final editor = key.currentState!;
      final bool immediate =
          defaultTargetPlatform == TargetPlatform.android ||
          defaultTargetPlatform == TargetPlatform.windows;
      void update(String text, [TextRange composing = TextRange.empty]) {
        final int caret = composing.isValid ? composing.end : text.length;
        editor.updateEditingValue(
          TextEditingValue(
            text: text,
            selection: TextSelection.collapsed(offset: caret),
            composing: composing,
          ),
        );
      }

      void check(String text, [TextRange range = TextRange.empty]) {
        expect(controller.text, text);
        expect(controller.value.composing, range);
      }

      update('你好啊朋友');
      update('你好啊朋友', const TextRange(start: 3, end: 5));
      update('你好啊朋友们', const TextRange(start: 3, end: 6));
      check(immediate ? '你好啊朋友' : '你好啊朋友们', TextRange(start: 3, end: immediate ? 5 : 6));
      update('你好啊朋友');
      update('你好啊朋友们', const TextRange(start: 3, end: 6));
      check('你好啊朋友');

      update('abc');
      update('abcdefgh', const TextRange(start: 5, end: 7));
      check(
        immediate ? 'abcde' : 'abcdefgh',
        immediate ? TextRange.empty : const TextRange(start: 5, end: 7),
      );

      update('abc');
      update('abDEc', const TextRange(start: 3, end: 4));
      update('abDEFc', const TextRange(start: 3, end: 5));
      check(immediate ? 'abDEc' : 'abDEFc', TextRange(start: 3, end: immediate ? 4 : 5));
      update('abDEc');
      update('abDEFc', const TextRange(start: 4, end: 5));
      check('abDEc');
    },
    variant: TargetPlatformVariant.all(),
  );
}
