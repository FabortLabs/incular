import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('floating reset uses the last drag point at every intermediate frame', (
    tester,
  ) async {
    const Color cursor = Color(0xff111ffb);
    final controller = TextEditingController(text: 'ABCDEFGHIJKLMNOPQRSTUVWXYZ\n1234567890');
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    EditableText.debugDeterministicCursor = true;
    addTearDown(() => EditableText.debugDeterministicCursor = false);
    controller.selection = const TextSelection.collapsed(offset: 0);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: EditableText(
          autofocus: true,
          controller: controller,
          focusNode: focus,
          style: const TextStyle(fontSize: 14),
          cursorColor: cursor,
          backgroundCursorColor: const Color(0xff222222),
          maxLines: 2,
        ),
      ),
    );
    await tester.pump();
    expect(focus.hasFocus, isTrue);
    final EditableTextState state = tester.state(find.byType(EditableText));
    final RenderEditable editable = state.renderEditable;
    final Color floating = cursor.withAlpha(191);
    Rect rect() {
      final canvas = TestRecordingCanvas();
      editable.paint(TestRecordingPaintingContext(canvas), Offset.zero);
      return canvas.invocations
          .map((record) => record.invocation)
          .where((call) => call.memberName == #drawRRect)
          .where(
            (call) =>
                (call.positionalArguments[1] as ui.Paint).color.toARGB32() == floating.toARGB32(),
          )
          .map((call) => (call.positionalArguments[0] as RRect).outerRect)
          .single;
    }

    void drag(FloatingCursorDragState phase, Offset offset) {
      state.updateFloatingCursor(RawFloatingCursorPoint(state: phase, offset: offset));
    }

    drag(FloatingCursorDragState.Start, Offset.zero);
    drag(FloatingCursorDragState.Update, const Offset(22, 8));
    await tester.pump();
    void check(Rect expected) {
      final Rect actual = rect();
      expect(actual.left, closeTo(expected.left, 1e-6));
      expect(actual.top, closeTo(expected.top, 1e-6));
      expect(actual.width, closeTo(expected.width, 1e-6));
      expect(actual.height, closeTo(expected.height, 1e-6));
    }

    check(const Rect.fromLTWH(22.5, 9, 3, 12));
    drag(FloatingCursorDragState.End, Offset.zero);
    await tester.pump();
    for (final Rect expected in const [
      Rect.fromLTWH(24.48, 11.52, 2.64, 11.28),
      Rect.fromLTWH(26.02, 13.48, 2.36, 10.72),
      Rect.fromLTWH(27.12, 14.88, 2.16, 10.32),
      Rect.fromLTWH(27.78, 15.72, 2.04, 10.08),
      Rect.fromLTWH(28, 16, 2, 10),
    ]) {
      await tester.pump(const Duration(milliseconds: 25));
      check(expected);
      expect(controller.selection.baseOffset, 0);
    }
    await tester.pump(const Duration(milliseconds: 1));
    expect(controller.selection.baseOffset, 29);
  });
}
