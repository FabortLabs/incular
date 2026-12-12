import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final keepFocus in [false, true]) {
    testWidgets(
      'a retained hidden editor keeps its client only with focus: $keepFocus',
      (WidgetTester tester) async {
        final focus = FocusNode();
        final text = TextEditingController(text: 'retained');
        addTearDown(focus.dispose);
        addTearDown(text.dispose);
        const key = ValueKey<String>('editor');
        final input = tester.testTextInput;

        Future<void> scene(bool visible) => tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: Visibility(
                visible: visible,
                maintainState: true,
                maintainFocusability: keepFocus,
                child: SizedBox(
                  width: 140,
                  child: EditableText(
                    key: key,
                    controller: text,
                    focusNode: focus,
                    style: const TextStyle(
                      color: Color(0xff000000),
                      fontSize: 16,
                    ),
                    cursorColor: const Color(0xff000000),
                    backgroundCursorColor: const Color(0xffaaaaaa),
                  ),
                ),
              ),
            ),
          ),
        );

        final field = find.byKey(key, skipOffstage: false);
        await scene(true);
        final element = tester.element(field);
        await tester.showKeyboard(field);
        expect(focus.hasPrimaryFocus, isTrue);
        expect(input.hasAnyClients, isTrue);

        input.log.clear();
        await scene(false);
        await tester.pump();
        expect(tester.element(field), same(element));
        expect(focus.hasPrimaryFocus, keepFocus);
        expect(input.hasAnyClients, keepFocus);
        expect(
          input.log.where((event) => event.method == 'TextInput.clearClient'),
          hasLength(keepFocus ? 0 : 1),
        );

        input.log.clear();
        await scene(true);
        expect(tester.element(field), same(element));
        expect(focus.hasPrimaryFocus, keepFocus);
        expect(input.hasAnyClients, keepFocus);
        expect(
          input.log.where((event) => event.method == 'TextInput.setClient'),
          isEmpty,
        );
        if (!keepFocus) {
          await tester.showKeyboard(field);
          expect(
            input.log.where((event) => event.method == 'TextInput.setClient'),
            hasLength(1),
          );
        }
        input.updateEditingValue(
          const TextEditingValue(
            text: 'edited',
            selection: TextSelection.collapsed(offset: 6),
          ),
        );
        expect(text.text, 'edited');
      },
    );
  }
}
