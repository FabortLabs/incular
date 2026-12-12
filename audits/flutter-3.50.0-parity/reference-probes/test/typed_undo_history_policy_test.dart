import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('typed undo records the latest allowed value per interval', (
    tester,
  ) async {
    final value = ValueNotifier<int>(0);
    final focus = FocusNode();
    final controller = UndoHistoryController();
    final restored = <int>[];
    addTearDown(value.dispose);
    addTearDown(focus.dispose);
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      UndoHistory<int>(
        value: value,
        focusNode: focus,
        controller: controller,
        shouldChangeUndoStack: (old, next) => next >= 0,
        undoStackModifier: (next) => next & ~1,
        onTriggered: (next) {
          restored.add(next);
          value.value = next;
        },
        child: Focus(focusNode: focus, child: const SizedBox.shrink()),
      ),
    );
    const delay = Duration(milliseconds: 500);
    await tester.pump(delay);
    value.value = -1;
    await tester.pump(delay);
    expect(controller.value, UndoHistoryValue.empty);

    value.value = 3;
    await tester.pump(const Duration(milliseconds: 100));
    value.value = 5;
    await tester.pump(const Duration(milliseconds: 399));
    expect(controller.value, UndoHistoryValue.empty);
    await tester.pump(const Duration(milliseconds: 1));
    expect(controller.value, const UndoHistoryValue(canUndo: true));
    controller.undo();
    expect(value.value, 0);
    controller.redo();
    expect(value.value, 4);

    value.value = 7;
    controller.undo();
    expect(value.value, 4);
    controller.undo();
    expect(value.value, 0);
    expect(restored, [0, 4, 4, 0]);
    await tester.pump(delay);
    expect(value.value, 0);
  });
}
