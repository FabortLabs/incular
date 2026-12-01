import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('tapping an inline editor focuses that child, not its sibling', (tester) async {
    final first = FocusNode();
    final second = FocusNode();
    final firstText = TextEditingController();
    final secondText = TextEditingController();
    addTearDown(first.dispose);
    addTearDown(second.dispose);
    addTearDown(firstText.dispose);
    addTearDown(secondText.dispose);
    Widget editor(String name, FocusNode node, TextEditingController text) {
      return SizedBox(
        width: 70,
        height: 25,
        child: EditableText(
          key: ValueKey(name),
          controller: text,
          focusNode: node,
          style: const TextStyle(fontSize: 14),
          cursorColor: const Color(0xfff44336),
          backgroundCursorColor: const Color(0xfff44336),
        ),
      );
    }

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ColoredBox(
          color: const Color(0xff00ff00),
          child: Text.rich(
            TextSpan(
              text: 'My name is: ',
              style: const TextStyle(fontSize: 20),
              children: [
                WidgetSpan(child: editor('first', first, firstText)),
                const TextSpan(text: ', and my favorite city is: '),
                WidgetSpan(child: editor('second', second, secondText)),
              ],
            ),
          ),
        ),
      ),
    );
    expect(first.hasFocus, isFalse);
    expect(second.hasFocus, isFalse);
    final firstFinder = find.byKey(const ValueKey('first'));
    final secondFinder = find.byKey(const ValueKey('second'));
    expect(tester.getSize(firstFinder), const Size(70, 25));
    expect(tester.getSize(secondFinder), const Size(70, 25));
    await tester.tap(secondFinder);
    await tester.pump();
    expect(first.hasFocus, isFalse);
    expect(second.hasFocus, isTrue);
    await tester.enterText(secondFinder, 'Coimbatore');
    expect(firstText.text, isEmpty);
    expect(secondText.text, 'Coimbatore');
    await tester.tap(firstFinder);
    await tester.pump();
    expect(first.hasFocus, isTrue);
    expect(second.hasFocus, isFalse);
  });
}
