import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A touch on a projected glyph puts the focused caret at that glyph',
    (tester) async {
      final controller = TextEditingController.fromValue(
        const TextEditingValue(
          text: 'aaaaaaaaaa',
          selection: TextSelection.collapsed(offset: 0),
        ),
      );
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: Transform(
              transform: Matrix4.identity()..setEntry(3, 1, 0.01),
              child: SizedBox(
                width: 400,
                child: EditableText(
                  controller: controller,
                  focusNode: focus,
                  style: const TextStyle(fontFamily: 'Ahem', fontSize: 14),
                  cursorColor: const Color(0xFF000000),
                  backgroundCursorColor: const Color(0xFFFFFFFF),
                ),
              ),
            ),
          ),
        ),
      );
      final state = tester.state<EditableTextState>(find.byType(EditableText));
      final painted = state.renderEditable.localToGlobal(const Offset(84, 12));
      expect(painted.dx, closeTo(75, 0.001));
      expect(painted.dy, closeTo(12 / 1.12, 0.001));
      await tester.tapAt(painted);
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      expect(controller.selection, const TextSelection.collapsed(offset: 6));
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );
}
