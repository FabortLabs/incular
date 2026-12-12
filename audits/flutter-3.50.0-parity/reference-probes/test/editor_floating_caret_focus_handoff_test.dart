import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final bool preserveRange in [false, true]) {
    testWidgets('floating reset after a focus handoff (range: $preserveRange)', (tester) async {
      const Color oldCaret = Color(0xff2244ee);
      const Color newCaret = Color(0xffee4422);
      final original = TextEditingController(text: 'ABCDEFGHIJ');
      final next = TextEditingController(text: 'Second editor');
      final originalFocus = FocusNode(debugLabel: 'original');
      final nextFocus = FocusNode(debugLabel: 'next');
      final causes = <SelectionChangedCause?>[];
      addTearDown(original.dispose);
      addTearDown(next.dispose);
      addTearDown(originalFocus.dispose);
      addTearDown(nextFocus.dispose);
      EditableText.debugDeterministicCursor = true;
      addTearDown(() => EditableText.debugDeterministicCursor = false);
      final originalKey = GlobalKey<EditableTextState>();
      final nextKey = GlobalKey<EditableTextState>();
      original.selection = const TextSelection.collapsed(offset: 0);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Column(
            children: [
              EditableText(
                key: originalKey,
                autofocus: true,
                controller: original,
                focusNode: originalFocus,
                backgroundCursorColor: const Color(0xff222222),
                cursorColor: oldCaret,
                style: const TextStyle(fontSize: 14),
                onSelectionChanged: (_, cause) => causes.add(cause),
              ),
              EditableText(
                key: nextKey,
                controller: next,
                focusNode: nextFocus,
                backgroundCursorColor: const Color(0xff222222),
                cursorColor: newCaret,
                style: const TextStyle(fontSize: 14),
              ),
            ],
          ),
        ),
      );
      await tester.pump();
      expect(originalFocus.hasFocus, isTrue);
      final EditableTextState editor = originalKey.currentState!;
      void update(FloatingCursorDragState phase, [double x = 0]) {
        editor.updateFloatingCursor(RawFloatingCursorPoint(state: phase, offset: Offset(x, 0)));
      }

      update(FloatingCursorDragState.Start);
      update(FloatingCursorDragState.Update, 55);
      await tester.pump();
      expect(editor.renderEditable, paints..rrect(color: oldCaret.withOpacity(0.75)));
      if (preserveRange) {
        original.selection = const TextSelection(baseOffset: 0, extentOffset: 2);
      }
      causes.clear();
      update(FloatingCursorDragState.End);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
      nextFocus.requestFocus();
      await tester.pump();
      expect(nextFocus.hasFocus, isTrue);
      expect(tester.testTextInput.editingState?['text'], 'Second editor');
      tester.testTextInput.log.clear();
      await tester.pump(const Duration(milliseconds: 66));
      await tester.pump();
      final List<String> messages = tester.testTextInput.log.map((call) => call.method).toList();
      if (preserveRange) {
        expect(original.selection, const TextSelection(baseOffset: 0, extentOffset: 2));
        expect(nextFocus.hasPrimaryFocus, isTrue);
        expect(causes, isEmpty);
        expect(messages, isEmpty);
        expect(tester.testTextInput.editingState?['text'], 'Second editor');
      } else {
        expect(original.selection, const TextSelection.collapsed(offset: 4));
        expect(originalFocus.hasPrimaryFocus, isTrue);
        expect(causes, [SelectionChangedCause.forcePress]);
        expect(
          messages,
          containsAllInOrder([
            'TextInput.clearClient',
            'TextInput.setClient',
            'TextInput.setEditingState',
            'TextInput.show',
          ]),
        );
        expect(tester.testTextInput.editingState?['text'], 'ABCDEFGHIJ');
      }
      expect(editor.renderEditable, isNot(paints..rrect(color: oldCaret.withOpacity(0.75))));
      expect(nextKey.currentState, isNotNull);
    });
  }
}
