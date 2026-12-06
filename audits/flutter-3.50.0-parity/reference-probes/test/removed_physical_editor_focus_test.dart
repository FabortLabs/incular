import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final useModel in [false, true]) {
    testWidgets(
      'Removing a focused physical ${useModel ? 'model' : 'shape'} child closes input',
      (tester) async {
        final show = ValueNotifier(true);
        final focus = FocusNode();
        final text = TextEditingController(text: 'draft');
        addTearDown(show.dispose);
        addTearDown(focus.dispose);
        addTearDown(text.dispose);
        const surface = ValueKey('physical editor surface');
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Overlay.wrap(
              child: Center(
                child: SizedBox(
                  width: 180,
                  height: 40,
                  child: ValueListenableBuilder<bool>(
                    valueListenable: show,
                    builder: (_, visible, _) {
                      final child = visible
                          ? EditableText(
                              controller: text,
                              focusNode: focus,
                              style: const TextStyle(
                                fontSize: 14,
                                color: Color(0xff000000),
                              ),
                              cursorColor: const Color(0xff000000),
                              backgroundCursorColor: const Color(0xff000000),
                            )
                          : null;
                      return useModel
                          ? PhysicalModel(
                              key: surface,
                              color: const Color(0xffffffff),
                              elevation: 4,
                              child: child,
                            )
                          : PhysicalShape(
                              key: surface,
                              clipper: const ShapeBorderClipper(
                                shape: CircleBorder(),
                              ),
                              color: const Color(0xffffffff),
                              elevation: 4,
                              child: child,
                            );
                    },
                  ),
                ),
              ),
            ),
          ),
        );
        final shell = tester.renderObject(find.byKey(surface));
        final tap =
            tester.getTopLeft(find.byKey(surface)) + const Offset(90, 20);
        await tester.tapAt(tap);
        await tester.pump();
        final firstEditor = tester.state(find.byType(EditableText));
        expect(focus.hasPrimaryFocus, isTrue);
        expect(tester.testTextInput.isVisible, isTrue);

        tester.testTextInput.log.clear();
        show.value = false;
        await tester.pump();
        await tester.pump();
        expect(tester.renderObject(find.byKey(surface)), same(shell));
        expect(find.byType(EditableText), findsNothing);
        expect(focus.hasPrimaryFocus, isFalse);
        expect(tester.testTextInput.isVisible, isFalse);
        final closed = tester.testTextInput.log.where(
          (c) => c.method == 'TextInput.clearClient',
        );
        expect(closed, hasLength(1));
        await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
        expect(text.text, 'draft');

        show.value = true;
        await tester.pump();
        expect(tester.renderObject(find.byKey(surface)), same(shell));
        expect(
          tester.state(find.byType(EditableText)),
          isNot(same(firstEditor)),
        );
        expect(focus.hasPrimaryFocus, isFalse);
        await tester.tapAt(tap);
        await tester.pump();
        expect(focus.hasPrimaryFocus, isTrue);
        expect(tester.testTextInput.isVisible, isTrue);
      },
    );
  }
}
