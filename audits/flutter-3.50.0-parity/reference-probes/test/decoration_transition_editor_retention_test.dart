import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final position in DecorationPosition.values) {
    testWidgets(
      'Mixed decoration animation retains input at ${position.name}',
      (WidgetTester tester) async {
        final focus = FocusNode();
        final text = TextEditingController(text: 'draft');
        final clock = AnimationController(
          vsync: tester,
          duration: const Duration(milliseconds: 200),
        );
        addTearDown(clock.dispose);
        addTearDown(focus.dispose);
        addTearDown(text.dispose);
        const key = ValueKey<String>('transition editor');
        const ink = Color(0x110000ff);
        final decoration = DecorationTween(
          begin: const BoxDecoration(color: ink),
          end: const ShapeDecoration(color: ink, shape: StadiumBorder()),
        ).animate(clock);
        await tester.pumpWidget(
          TestWidgetsApp(
            home: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 200,
                height: 36,
                child: DecoratedBoxTransition(
                  position: position,
                  decoration: decoration,
                  child: EditableText(
                    key: key,
                    controller: text,
                    focusNode: focus,
                    textDirection: TextDirection.ltr,
                    style: const TextStyle(color: Color(0xff000000)),
                    cursorColor: const Color(0xff000000),
                    backgroundCursorColor: const Color(0xff888888),
                  ),
                ),
              ),
            ),
          ),
        );
        final editor = find.byKey(key);
        await tester.tap(editor);
        await tester.pump();
        final element = tester.element(editor);
        final render = tester.renderObject(editor);
        final geometry = tester.getRect(editor);
        const range = TextSelection(baseOffset: 1, extentOffset: 3);
        text.selection = range;
        for (final value in [0.25, 1.0, 0.25, 0.0]) {
          clock.value = value;
          await tester.pump();
          expect(tester.element(editor), same(element));
          expect(tester.renderObject(editor), same(render));
          expect(tester.getRect(editor), geometry);
          expect(text.selection, range);
          expect(focus.hasPrimaryFocus, isTrue);
          expect(tester.testTextInput.isVisible, isTrue);
        }
        await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
        expect(text.text, 'dft');
        expect(text.selection, const TextSelection.collapsed(offset: 1));
        await tester.pumpWidget(const SizedBox());
      },
    );
  }
}
