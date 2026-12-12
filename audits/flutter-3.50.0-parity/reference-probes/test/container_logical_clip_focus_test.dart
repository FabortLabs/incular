import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A live Container clip can gain a logical corner without remounting',
    (WidgetTester tester) async {
      final focus = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(focus.dispose);
      addTearDown(text.dispose);
      const key = ValueKey<String>('clipped editor');
      const blue = Color(0x110000ff);
      const plain = BoxDecoration(color: blue);
      const rounded = BoxDecoration(
        color: blue,
        borderRadius: BorderRadiusDirectional.only(
          topStart: Radius.elliptical(16, 8),
        ),
      );
      Widget scene(bool logical, TextDirection direction) => TestWidgetsApp(
        home: Directionality(
          textDirection: direction,
          child: Align(
            alignment: Alignment.topLeft,
            child: Container(
              width: 200,
              height: 36,
              padding: const EdgeInsets.all(4),
              decoration: logical ? rounded : plain,
              clipBehavior: Clip.hardEdge,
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
      for (final (logical, direction) in [
        (true, TextDirection.ltr),
        (true, TextDirection.rtl),
        (false, TextDirection.rtl),
        (true, TextDirection.rtl),
      ]) {
        await tester.pumpWidget(scene(logical, direction));
        expect(tester.element(editor), same(element));
        expect(tester.renderObject(editor), same(render));
        expect(tester.getRect(editor), geometry);
        expect(focus.hasPrimaryFocus, isTrue);
        expect(tester.testTextInput.isVisible, isTrue);
        expect(text.selection, range);
        final ClipPath clip = tester.widget<ClipPath>(find.byType(ClipPath));
        final path = clip.clipper!.getClip(const Size(200, 36));
        expect(
          path.contains(const Offset(1, 1)),
          !logical || direction == TextDirection.rtl,
        );
        expect(
          path.contains(const Offset(199, 1)),
          !logical || direction == TextDirection.ltr,
        );
      }
      await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
      expect(text.text, 'dft');
      expect(text.selection, const TextSelection.collapsed(offset: 1));
    },
  );
}
