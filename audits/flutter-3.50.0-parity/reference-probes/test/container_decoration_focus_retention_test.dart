import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final directional in [false, true]) {
    testWidgets(
      'Moving a shadowed decoration leaves the editor connected (directional: $directional)',
      (WidgetTester tester) async {
        final direction = directional ? TextDirection.rtl : TextDirection.ltr;
        final focus = FocusNode();
        final text = TextEditingController(text: 'draft');
        addTearDown(focus.dispose);
        addTearDown(text.dispose);
        final decoration = BoxDecoration(
          borderRadius: directional
              ? const BorderRadiusDirectional.only(
                  topStart: Radius.elliptical(16, 8),
                )
              : null,
          color: Color(0x110000ff),
          boxShadow: <BoxShadow>[
            BoxShadow(color: Color(0x22800000), offset: Offset(2, 3)),
          ],
        );
        if (directional) {
          const size = Size(200, 36);
          expect(
            decoration.hitTest(
              size,
              const Offset(1, 1),
              textDirection: direction,
            ),
            isTrue,
          );
          expect(
            decoration.hitTest(
              size,
              const Offset(199, 1),
              textDirection: direction,
            ),
            isFalse,
          );
        }
        const key = ValueKey<String>('draft editor');
        Widget scene(bool foreground) => TestWidgetsApp(
          home: Directionality(
            textDirection: direction,
            child: Align(
              alignment: Alignment.topLeft,
              child: Container(
                width: 200,
                height: 36,
                padding: const EdgeInsets.all(4),
                decoration: foreground ? null : decoration,
                foregroundDecoration: foreground ? decoration : null,
                child: EditableText(
                  key: key,
                  controller: text,
                  focusNode: focus,
                  style: const TextStyle(color: Color(0xff000000)),
                  cursorColor: const Color(0xff000000),
                  backgroundCursorColor: const Color(0xff888888),
                ),
              ),
            ),
          ),
        );

        await tester.pumpWidget(scene(true));
        final editor = find.byKey(key);
        await tester.tap(editor);
        await tester.pump();
        final element = tester.element(editor);
        final render = tester.renderObject(editor);
        const range = TextSelection(baseOffset: 1, extentOffset: 3);
        text.selection = range;
        for (final foreground in [false, true, false]) {
          await tester.pumpWidget(scene(foreground));
          expect(tester.element(editor), same(element));
          expect(tester.renderObject(editor), same(render));
          expect(focus.hasPrimaryFocus, isTrue);
          expect(tester.testTextInput.isVisible, isTrue);
          expect(text.selection, range);
        }
        await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
        expect(text.text, 'dft');
        expect(text.selection, const TextSelection.collapsed(offset: 1));
      },
    );
  }
}
