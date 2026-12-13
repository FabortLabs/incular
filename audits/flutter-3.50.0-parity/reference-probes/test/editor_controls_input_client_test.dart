import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Handles extends EmptyTextSelectionControls
    with TextSelectionHandleControls {}

void main() {
  testWidgets(
    'changing selection controls preserves the composing input client',
    (WidgetTester tester) async {
      final controller = TextEditingController();
      final focus = FocusNode();
      final key = GlobalKey<EditableTextState>();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);

      Future<void> build(bool controls) => tester.pumpWidget(
        TestWidgetsApp(
          home: EditableText(
            key: key,
            autofocus: true,
            controller: controller,
            focusNode: focus,
            style: const TextStyle(fontSize: 14),
            cursorColor: const Color(0xffffffff),
            backgroundCursorColor: const Color(0xff333333),
            selectionControls: controls ? _Handles() : null,
            enableInteractiveSelection: controls,
          ),
        ),
      );

      await build(true);
      await tester.pump();
      final originalState = key.currentState!;
      expect(focus.hasPrimaryFocus, isTrue);
      final attach = tester.testTextInput.log.lastWhere(
        (call) => call.method == 'TextInput.setClient',
      );
      final client = (attach.arguments as List<dynamic>).first as int;

      Future<void> update(String text, int caret, int start, int end) async {
        await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
          'flutter/textinput',
          const JSONMethodCodec().encodeMethodCall(
            MethodCall('TextInputClient.updateEditingState', <dynamic>[
              client,
              <String, dynamic>{
                'text': text,
                'selectionBase': caret,
                'selectionExtent': caret,
                'selectionAffinity': 'TextAffinity.downstream',
                'selectionIsDirectional': false,
                'composingBase': start,
                'composingExtent': end,
              },
            ]),
          ),
          (_) {},
        );
        await tester.pump();
      }

      await update('ka', 2, 0, 2);
      expect(controller.value.composing, const TextRange(start: 0, end: 2));
      tester.testTextInput.log.clear();
      await build(false);
      await tester.pump();
      expect(identical(key.currentState, originalState), isTrue);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(controller.value.composing, const TextRange(start: 0, end: 2));
      expect(
        tester.testTextInput.log.map((call) => call.method),
        isNot(
          contains(
            anyOf(
              'TextInput.setClient',
              'TextInput.clearClient',
              'TextInput.hide',
            ),
          ),
        ),
      );

      await update('か', 1, -1, -1);
      expect(controller.text, 'か');
      expect(controller.value.composing, TextRange.empty);
      expect(controller.selection, const TextSelection.collapsed(offset: 1));
    },
  );
}
