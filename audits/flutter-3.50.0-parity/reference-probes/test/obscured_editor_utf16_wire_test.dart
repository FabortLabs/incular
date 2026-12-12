import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'an obscured editor publishes the actual UTF-16 caret to its text host',
    (tester) async {
      final controller = TextEditingController(text: '👨‍👩‍👦');
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: EditableText(
              controller: controller,
              focusNode: focus,
              obscureText: true,
              style: const TextStyle(fontFamily: 'FlutterTest', fontSize: 14),
              cursorColor: const Color(0xff000000),
              backgroundCursorColor: const Color(0xff666666),
            ),
          ),
        ),
      );
      await tester.showKeyboard(find.byType(EditableText));
      expect(focus.hasPrimaryFocus, isTrue);
      for (final caret in [7, 6, 7, 8]) {
        tester.testTextInput.log.clear();
        controller.selection = TextSelection.collapsed(offset: caret);
        await tester.idle();
        final writes = tester.testTextInput.log.where(
          (call) => call.method == 'TextInput.setEditingState',
        );
        expect(writes.length, 1);
        final state = tester.testTextInput.editingState!;
        expect(state['text'], '👨‍👩‍👦');
        expect(state['selectionBase'], caret);
        expect(state['selectionExtent'], caret);
        tester.testTextInput.log.clear();
        await tester.pump();
        expect(
          tester.testTextInput.log.where(
            (call) => call.method == 'TextInput.setEditingState',
          ),
          isEmpty,
        );
      }
    },
  );
}
