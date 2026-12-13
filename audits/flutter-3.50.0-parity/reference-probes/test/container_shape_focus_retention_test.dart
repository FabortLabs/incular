import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final clipped in [false, true]) {
    testWidgets(
      'Switching between box and shape decorations preserves the mounted editor (clipped: $clipped)',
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
                clipBehavior: clipped ? Clip.hardEdge : Clip.none,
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
          final clipFinder = find.byType(ClipPath);
          if (clipped) {
            final clip = tester.widget<ClipPath>(clipFinder);
            final path = clip.clipper!.getClip(const Size(200, 36));
            expect(path.contains(const Offset(1, 1)), !useShape);
            expect(path.contains(const Offset(100, 18)), isTrue);
          } else {
            expect(clipFinder, findsNothing);
          }
        }
        await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
        expect(text.text, 'dft');
        expect(text.selection, const TextSelection.collapsed(offset: 1));
      },
    );
  }
}
