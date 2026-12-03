import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Switching between box and shape decorations preserves the mounted editor',
    (WidgetTester tester) async {
      final focus = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(focus.dispose);
      addTearDown(text.dispose);
      const key = ValueKey<String>('shape editor');
      const blue = Color(0x110000ff);
      const plain = BoxDecoration(color: blue);
      const rounded = ShapeDecoration(color: blue, shape: StadiumBorder());
      Widget scene(bool useShape, TextDirection direction) => TestWidgetsApp(
        home: Directionality(
          textDirection: direction,
          child: Align(
            alignment: Alignment.topLeft,
            child: Container(
              width: 200,
              height: 36,
              padding: const EdgeInsets.all(4),
              decoration: useShape ? rounded : plain,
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

      await tester.pumpWidget(scene(false, TextDirection.ltr));
      final editor = find.byKey(key);
      await tester.tap(editor);
      await tester.pump();
      final element = tester.element(editor);
      final render = tester.renderObject(editor);
      final geometry = tester.getRect(editor);
      const range = TextSelection(baseOffset: 1, extentOffset: 3);
      text.selection = range;
      for (final (useShape, direction) in [
        (true, TextDirection.ltr),
        (true, TextDirection.rtl),
        (false, TextDirection.rtl),
        (true, TextDirection.rtl),
      ]) {
        await tester.pumpWidget(scene(useShape, direction));
        expect(tester.element(editor), same(element));
        expect(tester.renderObject(editor), same(render));
        expect(tester.getRect(editor), geometry);
        expect(focus.hasPrimaryFocus, isTrue);
        expect(tester.testTextInput.isVisible, isTrue);
        expect(text.selection, range);
        expect(find.byType(ClipPath), findsNothing);
      }
      await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
      expect(text.text, 'dft');
      expect(text.selection, const TextSelection.collapsed(offset: 1));
    },
  );
}
