import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('An unpainted logo margin is still hit inside its decoration', (
    WidgetTester tester,
  ) async {
    var hits = 0;
    await tester.pumpWidget(
      TestWidgetsApp(
        home: Align(
          alignment: Alignment.topLeft,
          child: GestureDetector(
            onTap: () => hits++,
            child: Container(
              width: 100,
              height: 100,
              decoration: const FlutterLogoDecoration(
                margin: EdgeInsets.all(30),
              ),
              child: const SizedBox(),
            ),
          ),
        ),
      ),
    );
    await tester.tapAt(const Offset(1, 1));
    expect(hits, 1);
    await tester.tapAt(const Offset(99, 99));
    expect(hits, 2);
    await tester.tapAt(const Offset(100, 50));
    expect(hits, 2);
  });
  for (final clipped in [false, true]) {
    testWidgets(
      'Switching between box and logo decorations preserves the mounted editor (clipped: $clipped)',
      (WidgetTester tester) async {
        final focus = FocusNode();
        final text = TextEditingController(text: 'draft');
        addTearDown(focus.dispose);
        addTearDown(text.dispose);
        const key = ValueKey<String>('logo editor');
        const blue = Color(0x110000ff);
        const plain = BoxDecoration(color: blue);
        const logo = FlutterLogoDecoration();
        Widget scene(bool useLogo, TextDirection direction) => TestWidgetsApp(
          home: Directionality(
            textDirection: direction,
            child: Align(
              alignment: Alignment.topLeft,
              child: Container(
                width: 200,
                height: 36,
                padding: const EdgeInsets.all(4),
                decoration: useLogo ? logo : plain,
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
        for (final (useLogo, direction) in [
          (true, TextDirection.ltr),
          (true, TextDirection.rtl),
          (false, TextDirection.rtl),
          (true, TextDirection.rtl),
        ]) {
          await tester.pumpWidget(scene(useLogo, direction));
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
            expect(path.contains(const Offset(1, 1)), isTrue);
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
