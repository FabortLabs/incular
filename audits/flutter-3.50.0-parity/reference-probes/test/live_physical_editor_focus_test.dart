import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _EditorClip extends CustomClipper<Path> {
  _EditorClip(this.x) : super(reclip: x);
  final ValueNotifier<double> x;

  @override
  Path getClip(Size size) =>
      Path()..addRect(Rect.fromLTWH(x.value, 0, 60, size.height));

  @override
  bool shouldReclip(_EditorClip old) => !identical(x, old.x);
}

void main() {
  testWidgets(
    'A live physical clip never replaces the focused editor or its input connection',
    (tester) async {
      final x = ValueNotifier(0.0);
      final focus = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(x.dispose);
      addTearDown(focus.dispose);
      addTearDown(text.dispose);
      const clipKey = ValueKey('editor clip');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: DefaultTextEditingShortcuts(
            child: Center(
              child: SizedBox(
                width: 180,
                height: 40,
                child: PhysicalShape(
                  key: clipKey,
                  clipper: _EditorClip(x),
                  color: const Color(0xffffffff),
                  clipBehavior: Clip.hardEdge,
                  child: EditableText(
                    controller: text,
                    focusNode: focus,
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
          ),
        ),
      );
      final origin = tester.getTopLeft(find.byKey(clipKey));
      await tester.tapAt(origin + const Offset(10, 8));
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      expect(tester.testTextInput.isVisible, isTrue);
      final editor = tester.state<EditableTextState>(find.byType(EditableText));
      text.selection = const TextSelection(baseOffset: 1, extentOffset: 3);
      await tester.pump();
      tester.testTextInput.log.clear();

      x.value = 120;
      await tester.pump();
      expect(tester.state(find.byType(EditableText)), same(editor));
      expect(focus.hasPrimaryFocus, isTrue);
      expect(
        text.selection,
        const TextSelection(baseOffset: 1, extentOffset: 3),
      );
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
    },
  );
}
