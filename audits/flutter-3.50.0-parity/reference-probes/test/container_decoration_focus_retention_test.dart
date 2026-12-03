import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Moving a shadowed decoration leaves the editor connected', (
    WidgetTester tester,
  ) async {
    final focus = FocusNode();
    final text = TextEditingController(text: 'draft');
    addTearDown(focus.dispose);
    addTearDown(text.dispose);
    const decoration = BoxDecoration(
      color: Color(0x110000ff),
      boxShadow: <BoxShadow>[
        BoxShadow(color: Color(0x22800000), offset: Offset(2, 3)),
      ],
    );
    const key = ValueKey<String>('draft editor');
    Widget scene(bool foreground) => TestWidgetsApp(
      home: Align(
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
  });
}
