import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'state and editor actions from a retired text client are ignored',
    (WidgetTester tester) async {
      final a = TextEditingController(text: 'a');
      final b = TextEditingController(text: 'b');
      final aFocus = FocusNode();
      final bFocus = FocusNode();
      final submissions = <String>[];
      addTearDown(a.dispose);
      addTearDown(b.dispose);
      addTearDown(aFocus.dispose);
      addTearDown(bFocus.dispose);

      Widget field(
        TextEditingController text,
        FocusNode focus, {
        ValueChanged<String>? submit,
      }) {
        return SizedBox(
          width: 160,
          child: EditableText(
            controller: text,
            focusNode: focus,
            style: const TextStyle(color: Color(0xff000000), fontSize: 16),
            cursorColor: const Color(0xff000000),
            backgroundCursorColor: const Color(0xffaaaaaa),
            onSubmitted: submit,
          ),
        );
      }

      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Column(
            children: [
              field(a, aFocus),
              field(b, bFocus, submit: submissions.add),
            ],
          ),
        ),
      );

      int client() =>
          (tester.testTextInput.log
                          .lastWhere(
                            (call) => call.method == 'TextInput.setClient',
                          )
                          .arguments
                      as List<Object?>)
                  .first!
              as int;
      await tester.showKeyboard(find.byType(EditableText).at(0));
      expect(aFocus.hasPrimaryFocus, isTrue);
      final retired = client();
      await tester.showKeyboard(find.byType(EditableText).at(1));
      expect(bFocus.hasPrimaryFocus, isTrue);
      final current = client();
      expect(current, isNot(retired));

      Future<void> send(String method, List<Object?> arguments) =>
          tester.binding.defaultBinaryMessenger.handlePlatformMessage(
            SystemChannels.textInput.name,
            SystemChannels.textInput.codec.encodeMethodCall(
              MethodCall(method, arguments),
            ),
            null,
          );
      TextEditingValue edit(String text) => TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      );

      const composing = TextRange(start: 0, end: 1);
      await send('TextInputClient.updateEditingState', [
        current,
        edit('b').copyWith(composing: composing).toJSON(),
      ]);
      expect(b.value.composing, composing);

      await send('TextInputClient.updateEditingState', [
        retired,
        edit('late').toJSON(),
      ]);
      await send('TextInputClient.performAction', [
        retired,
        'TextInputAction.done',
      ]);
      expect(a.text, 'a');
      expect(b.text, 'b');
      expect(b.value.composing, composing);
      expect(submissions, isEmpty);
      expect(bFocus.hasPrimaryFocus, isTrue);

      await send('TextInputClient.updateEditingState', [
        current,
        edit('new🙂').toJSON(),
      ]);
      expect(b.text, 'new🙂');
      await send('TextInputClient.performAction', [
        current,
        'TextInputAction.done',
      ]);
      expect(submissions, ['new🙂']);
    },
  );
}
