import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a controller listener error does not suppress the editable change callback',
    (tester) async {
      final text = TextEditingController(text: 'draft');
      final focus = FocusNode();
      addTearDown(text.dispose);
      addTearDown(focus.dispose);
      final changes = <String>[];
      await tester.pumpWidget(
        TestWidgetsApp(
          home: EditableText(
            controller: text,
            focusNode: focus,
            style: const TextStyle(color: Color(0xff000000)),
            cursorColor: const Color(0xff000000),
            backgroundCursorColor: const Color(0xff888888),
            onChanged: changes.add,
          ),
        ),
      );
      await tester.showKeyboard(find.byType(EditableText));
      await tester.pump();
      var thrown = false;
      text.addListener(() {
        if (text.text == 'fresh' && !thrown) {
          thrown = true;
          throw StateError('text observer failed');
        }
      });
      final later = <String>[];
      text.addListener(() => later.add(text.text));
      tester.testTextInput.enterText('fresh');
      await tester.pump();
      final failure = tester.takeException();
      expect(
        failure,
        isA<StateError>().having(
          (e) => e.message,
          'message',
          'text observer failed',
        ),
      );
      expect(later, contains('fresh'));
      expect(changes, ['fresh']);
      expect(text.text, 'fresh');
      expect(focus.hasPrimaryFocus, true);
      expect(tester.testTextInput.hasAnyClients, true);
    },
  );
}
