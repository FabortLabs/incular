import 'dart:ui' show SemanticsAction, SemanticsFlag;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a merged labelled editor exposes its live value and editing actions',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final controller = TextEditingController(text: 'hello')
        ..selection = const TextSelection.collapsed(offset: 1);
      final editorFocus = FocusNode();
      final outsideFocus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(editorFocus.dispose);
      addTearDown(outsideFocus.dispose);

      try {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Column(
              children: [
                MergeSemantics(
                  child: Column(
                    children: [
                      Semantics(
                        label: 'quantity',
                        child: const SizedBox(height: 20),
                      ),
                      EditableText(
                        controller: controller,
                        focusNode: editorFocus,
                        autofocus: true,
                        style: const TextStyle(fontSize: 14),
                        cursorColor: const Color(0xffffffff),
                        backgroundCursorColor: const Color(0xff333333),
                      ),
                    ],
                  ),
                ),
                Focus(
                  focusNode: outsideFocus,
                  child: const SizedBox(height: 20),
                ),
              ],
            ),
          ),
        );
        await tester.pump();
        final owner = tester.binding.pipelineOwner.semanticsOwner!;
        SemanticsNode group() =>
            tester.getSemantics(find.byType(MergeSemantics));
        final initial = group();
        final data = initial.getSemanticsData();
        expect(data.label, 'quantity');
        expect(data.value, 'hello');
        expect(data.hasFlag(SemanticsFlag.isTextField), isTrue);
        expect(data.hasFlag(SemanticsFlag.isFocused), isTrue);
        expect(data.hasAction(SemanticsAction.setText), isTrue);
        expect(data.hasAction(SemanticsAction.setSelection), isTrue);
        owner.performAction(initial.id, SemanticsAction.setText, 'changed');
        owner.performAction(
          initial.id,
          SemanticsAction.setSelection,
          <String, int>{'base': 1, 'extent': 4},
        );
        await tester.pump();
        expect(group().id, initial.id);
        expect(group().getSemanticsData().value, 'changed');
        expect(
          controller.selection,
          const TextSelection(baseOffset: 1, extentOffset: 4),
        );

        owner.performAction(
          initial.id,
          SemanticsAction.moveCursorForwardByCharacter,
          true,
        );
        await tester.pump();
        expect(
          controller.selection,
          const TextSelection(baseOffset: 1, extentOffset: 5),
        );

        outsideFocus.requestFocus();
        await tester.pump();
        await tester.pump();
        expect(group().id, initial.id);
        expect(
          group().getSemanticsData().hasAction(SemanticsAction.setText),
          isFalse,
        );
        owner.performAction(initial.id, SemanticsAction.setText, 'stale');
        expect(controller.text, 'changed');
        controller.text = 'model update';
        await tester.pump();
        expect(group().getSemanticsData().value, 'model update');
      } finally {
        semantics.dispose();
      }
    },
  );
}
