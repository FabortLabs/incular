import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('switching retained editor tabs releases the old client', (
    tester,
  ) async {
    final focus = [FocusNode(), FocusNode()];
    final text = [
      TextEditingController(text: 'first'),
      TextEditingController(text: 'second'),
    ];
    const keys = [ValueKey('first editor'), ValueKey('second editor')];
    for (final node in focus) {
      addTearDown(node.dispose);
    }
    for (final controller in text) {
      addTearDown(controller.dispose);
    }
    final input = tester.testTextInput;

    Future<void> scene(int? index) => tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            width: 160,
            child: IndexedStack(
              index: index,
              children: [
                for (var i = 0; i < 2; i++)
                  EditableText(
                    key: keys[i],
                    controller: text[i],
                    focusNode: focus[i],
                    selectAllOnFocus: false,
                    style: const TextStyle(
                      color: Color(0xff000000),
                      fontSize: 16,
                    ),
                    cursorColor: const Color(0xff000000),
                    backgroundCursorColor: const Color(0xffaaaaaa),
                  ),
              ],
            ),
          ),
        ),
      ),
    );

    final finders = [
      for (final key in keys) find.byKey(key, skipOffstage: false),
    ];
    int openedClient() =>
        (input.log
                        .singleWhere(
                          (call) => call.method == 'TextInput.setClient',
                        )
                        .arguments
                    as List)
                .first
            as int;
    int clearCount() => input.log
        .where((call) => call.method == 'TextInput.clearClient')
        .length;
    void expectClosed() {
      expect(input.hasAnyClients, isFalse);
      expect(
        input.log.where((call) => call.method == 'TextInput.setClient'),
        isEmpty,
      );
      expect(focus.map((node) => node.hasPrimaryFocus), [false, false]);
    }

    await scene(0);
    final retained = finders.map(tester.element).toList();
    input.log.clear();
    await tester.showKeyboard(finders[0]);
    final first = openedClient();
    expect(focus[0].hasPrimaryFocus, isTrue);

    input.log.clear();
    await scene(1);
    await tester.pump();
    expectClosed();
    expect(clearCount(), 1);
    focus[0].requestFocus();
    await tester.pump();
    expectClosed();

    input.log.clear();
    await tester.showKeyboard(finders[1]);
    final second = openedClient();
    expect(second, isNot(first));
    input.updateEditingValue(
      const TextEditingValue(
        text: 'second edited',
        selection: TextSelection.collapsed(offset: 13),
      ),
    );
    expect(text.map((controller) => controller.text), [
      'first',
      'second edited',
    ]);

    input.log.clear();
    await scene(null);
    await tester.pump();
    expectClosed();
    expect(clearCount(), 1);
    input.log.clear();
    await scene(0);
    await tester.pump();
    expectClosed();
    for (var i = 0; i < 2; i++) {
      expect(tester.element(finders[i]), same(retained[i]));
    }
    await tester.showKeyboard(finders[0]);
    expect(openedClient(), isNot(anyOf(first, second)));
    expect(focus[0].hasPrimaryFocus, isTrue);
  });
}
