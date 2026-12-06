import 'dart:ui' show SemanticsAction;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a stale editing request cannot mutate a blurred editor', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final first = TextEditingController(text: 'first');
    final second = TextEditingController(text: 'second');
    final firstFocus = FocusNode();
    final secondFocus = FocusNode();
    addTearDown(first.dispose);
    addTearDown(second.dispose);
    addTearDown(firstFocus.dispose);
    addTearDown(secondFocus.dispose);
    Widget editor(
      TextEditingController controller,
      FocusNode focus, {
      bool readOnly = false,
    }) => EditableText(
      controller: controller,
      focusNode: focus,
      readOnly: readOnly,
      style: const TextStyle(fontSize: 14),
      cursorColor: const Color(0xffffffff),
      backgroundCursorColor: const Color(0xff333333),
    );
    try {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Column(
            children: [
              editor(first, firstFocus),
              editor(second, secondFocus, readOnly: true),
            ],
          ),
        ),
      );
      final owner = tester.binding.pipelineOwner.semanticsOwner!;
      SemanticsNode findEditor(String value) {
        SemanticsNode? found;
        bool visit(SemanticsNode node) {
          if (node.getSemanticsData().value == value) {
            found = node;
            return false;
          }
          node.visitChildren(visit);
          return found == null;
        }

        visit(owner.rootSemanticsNode!);
        return found!;
      }

      void setText(SemanticsNode node, String text) =>
          owner.performAction(node.id, SemanticsAction.setText, text);
      void selectRange(SemanticsNode node, int base, int extent) =>
          owner.performAction(
            node.id,
            SemanticsAction.setSelection,
            <String, int>{'base': base, 'extent': extent},
          );

      final firstNode = findEditor('first');
      final secondNode = findEditor('second');
      expect(
        firstNode.getSemanticsData().hasAction(SemanticsAction.setText),
        isFalse,
      );
      expect(
        firstNode.getSemanticsData().hasAction(SemanticsAction.setSelection),
        isFalse,
      );
      final initial = first.value;
      setText(firstNode, 'changed');
      selectRange(firstNode, 1, 3);
      expect(first.value, initial);

      firstFocus.requestFocus();
      await tester.pump();
      await tester.pump();
      expect(firstFocus.hasPrimaryFocus, isTrue);
      expect(findEditor('first').id, firstNode.id);
      expect(
        firstNode.getSemanticsData().hasAction(SemanticsAction.setText),
        isTrue,
      );
      setText(firstNode, 'changed');
      selectRange(firstNode, 1, 3);
      expect(first.text, 'changed');
      expect(
        first.selection,
        const TextSelection(baseOffset: 1, extentOffset: 3),
      );

      secondFocus.requestFocus();
      await tester.pump();
      await tester.pump();
      expect(secondFocus.hasPrimaryFocus, isTrue);
      expect(findEditor('changed').id, firstNode.id);
      final blurred = first.value;
      setText(firstNode, 'stale');
      selectRange(firstNode, 0, 2);
      expect(first.value, blurred);
      setText(secondNode, 'changed');
      selectRange(secondNode, 1, 3);
      expect(second.text, 'second');
      expect(
        second.selection,
        const TextSelection(baseOffset: 1, extentOffset: 3),
      );
    } finally {
      semantics.dispose();
    }
  });
}
