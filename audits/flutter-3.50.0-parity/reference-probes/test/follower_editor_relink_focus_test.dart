import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A hidden unlinked follower does not discard its editor or input client',
    (tester) async {
      final linked = ValueNotifier(true);
      final focus = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(linked.dispose);
      addTearDown(focus.dispose);
      addTearDown(text.dispose);
      final link = LayerLink();
      const editor = ValueKey('follower editor');
      const tap = Offset(53, 31);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: DefaultTextEditingShortcuts(
            child: Overlay.wrap(
              child: ValueListenableBuilder<bool>(
                valueListenable: linked,
                builder: (_, present, _) => Stack(
                  children: [
                    if (present)
                      Positioned(
                        key: const ValueKey('leader slot'),
                        left: 40,
                        top: 20,
                        child: CompositedTransformTarget(
                          link: link,
                          child: const SizedBox.square(dimension: 20),
                        ),
                      ),
                    Positioned(
                      key: const ValueKey('follower slot'),
                      left: 0,
                      top: 0,
                      child: CompositedTransformFollower(
                        link: link,
                        offset: const Offset(5, 3),
                        showWhenUnlinked: false,
                        child: SizedBox(
                          width: 140,
                          height: 40,
                          child: EditableText(
                            key: editor,
                            focusNode: focus,
                            controller: text,
                            style: const TextStyle(
                              fontSize: 14,
                              color: Color(0xff000000),
                            ),
                            cursorColor: const Color(0xff000000),
                            backgroundCursorColor: const Color(0xff000000),
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tapAt(tap);
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      final state = tester.state(find.byKey(editor));
      final render = tester.renderObject(find.byKey(editor));
      const selected = TextSelection(baseOffset: 1, extentOffset: 3);
      text.selection = selected;
      await tester.pump();
      tester.testTextInput.log.clear();

      linked.value = false;
      await tester.pump();
      expect(tester.state(find.byKey(editor)), same(state));
      expect(tester.renderObject(find.byKey(editor)), same(render));
      expect(focus.hasPrimaryFocus, isTrue);
      expect(text.selection, selected);
      expect(tester.testTextInput.isVisible, isTrue);
      expect(
        tester.testTextInput.log.where(
          (call) => const [
            'TextInput.setClient',
            'TextInput.clearClient',
            'TextInput.hide',
          ].contains(call.method),
        ),
        isEmpty,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
      await tester.pump();
      expect(text.text, 'dft');

      focus.unfocus();
      await tester.pump();
      await tester.tapAt(tap);
      await tester.pump();
      expect(focus.hasPrimaryFocus, isFalse);
      linked.value = true;
      await tester.pump();
      await tester.tapAt(tap);
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      expect(tester.testTextInput.isVisible, isTrue);
      expect(tester.state(find.byKey(editor)), same(state));
    },
  );
}
