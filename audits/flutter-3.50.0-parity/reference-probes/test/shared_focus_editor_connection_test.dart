import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a shared focus node reopens input and retains both editors', (
    tester,
  ) async {
    final controller = TextEditingController();
    final focus = FocusNode();
    final scope = FocusScopeNode();
    final scroll = ScrollController();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    addTearDown(scope.dispose);
    addTearDown(scroll.dispose);
    final nameKey = GlobalKey<EditableTextState>();
    final phoneKey = GlobalKey<EditableTextState>();
    final editors = [
      for (final (key, type) in [
        (nameKey, TextInputType.text),
        (phoneKey, TextInputType.phone),
      ])
        EditableText(
          key: key,
          controller: controller,
          focusNode: focus,
          keyboardType: type,
          style: const TextStyle(fontSize: 14),
          cursorColor: const Color(0xff444444),
          backgroundCursorColor: const Color(0xff777777),
        ),
    ];
    await tester.pumpWidget(
      MediaQuery(
        data: const MediaQueryData(),
        child: Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 180,
              height: 80,
              child: FocusScope(
                node: scope,
                autofocus: true,
                child: ListView.builder(
                  controller: scroll,
                  cacheExtent: 0,
                  itemCount: 40,
                  itemExtent: 40,
                  itemBuilder: (_, index) =>
                      index < 2 ? editors[index] : const SizedBox.shrink(),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final name = nameKey.currentState!;
    final phone = phoneKey.currentState!;
    String? activeKeyboard() =>
        (tester.testTextInput.setClientArgs?['inputType'] as Map?)?['name']
            as String?;

    await tester.tap(find.byKey(nameKey));
    await tester.showKeyboard(find.byKey(nameKey));
    await tester.pump();
    expect(activeKeyboard(), 'TextInputType.text');
    controller.text = 'test';
    await tester.idle();
    expect(tester.testTextInput.editingState!['text'], 'test');
    expect(name.wantKeepAlive, isTrue);
    expect(phone.wantKeepAlive, isTrue);

    tester.testTextInput.log.clear();
    tester.testTextInput.closeConnection();
    await tester.pump();
    expect(name.wantKeepAlive, isFalse);
    expect(phone.wantKeepAlive, isFalse);
    expect(tester.testTextInput.log, isEmpty);

    await tester.tap(find.byKey(phoneKey));
    await tester.showKeyboard(find.byKey(phoneKey));
    await tester.pump();
    expect(activeKeyboard(), 'TextInputType.phone');
    controller.text = '650123123';
    await tester.idle();
    expect(tester.testTextInput.editingState!['text'], '650123123');
    expect(name.wantKeepAlive && phone.wantKeepAlive, isTrue);

    scroll.jumpTo(600);
    await tester.pumpAndSettle();
    expect(nameKey.currentState, same(name));
    expect(phoneKey.currentState, same(phone));
    tester.testTextInput.log.clear();
    tester.testTextInput.closeConnection();
    await tester.pumpAndSettle();
    expect(nameKey.currentState, isNull);
    expect(phoneKey.currentState, isNull);
    expect(tester.testTextInput.log, isEmpty);
  });

  testWidgets('a shared editor mounted during the focus joins keep-alive', (
    tester,
  ) async {
    final focus = FocusNode();
    final text = TextEditingController(text: 'draft');
    final scroll = ScrollController();
    addTearDown(focus.dispose);
    addTearDown(text.dispose);
    addTearDown(scroll.dispose);
    final firstKey = GlobalKey<EditableTextState>();
    final lateKey = GlobalKey<EditableTextState>();
    await tester.pumpWidget(
      MediaQuery(
        data: const MediaQueryData(),
        child: Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 180,
              height: 80,
              child: ListView.builder(
                controller: scroll,
                cacheExtent: 0,
                itemExtent: 40,
                itemCount: 40,
                itemBuilder: (_, index) {
                  if (index != 0 && index != 3) {
                    return const SizedBox.shrink();
                  }
                  return EditableText(
                    key: index == 0 ? firstKey : lateKey,
                    controller: text,
                    focusNode: focus,
                    style: const TextStyle(fontSize: 14),
                    cursorColor: const Color(0xff444444),
                    backgroundCursorColor: const Color(0xff777777),
                  );
                },
              ),
            ),
          ),
        ),
      ),
    );
    await tester.showKeyboard(find.byKey(firstKey));
    final first = firstKey.currentState!;
    expect(lateKey.currentState, isNull);

    scroll.jumpTo(120);
    await tester.pumpAndSettle();
    final late = lateKey.currentState!;
    expect(late.wantKeepAlive, isTrue);
    scroll.jumpTo(600);
    await tester.pumpAndSettle();
    expect(firstKey.currentState, same(first));
    expect(lateKey.currentState, same(late));

    tester.testTextInput.closeConnection();
    await tester.pumpAndSettle();
    expect(firstKey.currentState, isNull);
    expect(lateKey.currentState, isNull);
  });
}
