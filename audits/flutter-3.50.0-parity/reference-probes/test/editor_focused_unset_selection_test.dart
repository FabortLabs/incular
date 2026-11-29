import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('focused incoming unset selection collapses at the end of the edited text', (
    tester,
  ) async {
    final controller = TextEditingController();
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: EditableText(
          autofocus: true,
          controller: controller,
          focusNode: focus,
          style: const TextStyle(fontSize: 14),
          backgroundCursorColor: const Color(0xff333333),
          cursorColor: const Color(0xffeeeeee),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(focus.hasFocus, isTrue);
    final bool selectAll = defaultTargetPlatform == TargetPlatform.linux;
    for (final (String text, TextRange incoming, TextRange expected) in const [
      ('ABCDE', TextRange(start: 1, end: 3), TextRange.empty),
      ('FGHIJ', TextRange(start: 1, end: 5), TextRange(start: 1, end: 5)),
    ]) {
      tester.testTextInput.log.clear();
      tester.testTextInput.updateEditingValue(TextEditingValue(text: text, composing: incoming));
      await tester.pump();
      expect(controller.text, text);
      expect(
        controller.selection,
        TextSelection(baseOffset: selectAll ? 0 : text.length, extentOffset: text.length),
      );
      expect(controller.value.composing, selectAll ? TextRange.empty : expected);
      final updates = tester.testTextInput.log.where(
        (call) => call.method == 'TextInput.setEditingState',
      );
      expect(updates.length, 1);
      expect((updates.single.arguments as Map)['selectionExtent'], text.length);
      expect((updates.single.arguments as Map)['selectionBase'], selectAll ? 0 : text.length);
    }

    const valid = TextEditingValue(
      text: 'KLMNO',
      selection: TextSelection.collapsed(offset: 2),
      composing: TextRange(start: 1, end: 3),
    );
    tester.testTextInput.updateEditingValue(valid);
    await tester.pump();
    expect(controller.value, valid);
  }, variant: const TargetPlatformVariant({TargetPlatform.android, TargetPlatform.linux}));

  testWidgets('an unset selection is corrected after the length formatter runs', (tester) async {
    final controller = TextEditingController();
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: EditableText(
          autofocus: true,
          controller: controller,
          focusNode: focus,
          style: const TextStyle(fontSize: 14),
          backgroundCursorColor: const Color(0xff333333),
          cursorColor: const Color(0xffeeeeee),
          inputFormatters: [
            LengthLimitingTextInputFormatter(
              5,
              maxLengthEnforcement: MaxLengthEnforcement.truncateAfterCompositionEnds,
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'abcde',
        selection: TextSelection.collapsed(offset: 5),
        composing: TextRange(start: 1, end: 5),
      ),
    );
    await tester.pump();
    expect(controller.value.composing, const TextRange(start: 1, end: 5));
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: 'abcdef', composing: TextRange(start: 2, end: 5)),
    );
    await tester.pump();
    expect(
      controller.value,
      const TextEditingValue(text: 'abcdef', selection: TextSelection.collapsed(offset: 6)),
    );
  });
}
