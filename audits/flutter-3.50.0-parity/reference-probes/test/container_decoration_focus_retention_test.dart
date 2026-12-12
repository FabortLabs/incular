import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testRetainedDirectionalBorder();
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

void testRetainedDirectionalBorder() {
  testWidgets('Moving a start border adjusts padding without reconnecting', (
    WidgetTester tester,
  ) async {
    final focus = FocusNode();
    final text = TextEditingController(text: 'draft');
    addTearDown(focus.dispose);
    addTearDown(text.dispose);
    const key = ValueKey<String>('border editor');
    const decoration = BoxDecoration(
      color: Color(0x110000ff),
      border: BorderDirectional(
        start: BorderSide(width: 4, color: Color(0xffff0000)),
      ),
    );
    Widget scene(bool foreground, TextDirection direction) => TestWidgetsApp(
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
              textDirection: TextDirection.ltr,
              style: const TextStyle(color: Color(0xff000000)),
              cursorColor: const Color(0xff000000),
              backgroundCursorColor: const Color(0xff888888),
            ),
          ),
        ),
      ),
    );

    await tester.pumpWidget(scene(true, TextDirection.rtl));
    final editor = find.byKey(key);
    await tester.tap(editor);
    await tester.pump();
    final element = tester.element(editor);
    final render = tester.renderObject(editor);
    final initial = tester.getRect(editor);
    expect(initial.width, 192);
    const range = TextSelection(baseOffset: 1, extentOffset: 3);
    text.selection = range;
    for (final (foreground, direction, x, width) in [
      (false, TextDirection.rtl, 0, 188),
      (false, TextDirection.ltr, 4, 188),
      (true, TextDirection.ltr, 0, 192),
      (false, TextDirection.rtl, 0, 188),
    ]) {
      await tester.pumpWidget(scene(foreground, direction));
      expect(tester.element(editor), same(element));
      expect(tester.renderObject(editor), same(render));
      expect(focus.hasPrimaryFocus, isTrue);
      expect(tester.testTextInput.isVisible, isTrue);
      expect(text.selection, range);
      final geometry = tester.getRect(editor);
      expect(geometry.left, initial.left + x);
      expect(geometry.top, initial.top);
      expect(geometry.width, width);
      expect(geometry.height, initial.height);
    }
    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    expect(text.text, 'dft');
    expect(text.selection, const TextSelection.collapsed(offset: 1));
  });
}
