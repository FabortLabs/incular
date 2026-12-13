import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() => testCustomDirectionalBorder();

class AuthoredStartBorder extends BoxBorder {
  const AuthoredStartBorder(this.width);
  final double width;
  BorderDirectional get _border => BorderDirectional(
    start: BorderSide(width: width, color: const Color(0xffff0000)),
  );
  @override
  BorderSide get top => BorderSide.none;
  @override
  BorderSide get bottom => BorderSide.none;
  @override
  bool get isUniform => false;
  @override
  EdgeInsetsGeometry get dimensions => _border.dimensions;
  @override
  ShapeBorder scale(double t) => AuthoredStartBorder(width * t);
  @override
  void paint(
    Canvas canvas,
    Rect rect, {
    TextDirection? textDirection,
    BoxShape shape = BoxShape.rectangle,
    BorderRadius? borderRadius,
  }) => _border.paint(
    canvas,
    rect,
    textDirection: textDirection,
    shape: shape,
    borderRadius: borderRadius,
  );
}

void testCustomDirectionalBorder() {
  testWidgets(
    'Moving a custom start border adjusts padding without reconnecting',
    (WidgetTester tester) async {
      final focus = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(focus.dispose);
      addTearDown(text.dispose);
      const key = ValueKey<String>('custom border editor');
      const decoration = BoxDecoration(
        color: Color(0x110000ff),
        border: AuthoredStartBorder(4),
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
    },
  );
}
