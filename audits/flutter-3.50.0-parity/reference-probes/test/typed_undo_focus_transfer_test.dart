import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'the focused mounted history owns native undo and keeps its own values',
    (tester) async {
      final first = ValueNotifier<int>(0);
      final second = ValueNotifier<int>(100);
      final firstNode = FocusNode();
      final secondNode = FocusNode();
      final firstKey = GlobalKey<UndoHistoryState<int>>();
      final secondKey = GlobalKey<UndoHistoryState<int>>();
      addTearDown(first.dispose);
      addTearDown(second.dispose);
      addTearDown(firstNode.dispose);
      addTearDown(secondNode.dispose);

      Widget history(
        GlobalKey<UndoHistoryState<int>> key,
        ValueNotifier<int> value,
        FocusNode node,
      ) {
        return UndoHistory<int>(
          key: key,
          value: value,
          focusNode: node,
          onTriggered: (next) => value.value = next,
          child: Focus(
            focusNode: node,
            child: const SizedBox.square(dimension: 20),
          ),
        );
      }

      Widget scene({required bool keepSecond}) {
        return Directionality(
          textDirection: TextDirection.ltr,
          child: Row(
            children: [
              history(firstKey, first, firstNode),
              if (keepSecond) history(secondKey, second, secondNode),
            ],
          ),
        );
      }

      await tester.pumpWidget(scene(keepSecond: true));
      expect(UndoManager.client, isNull);
      await tester.pump(const Duration(milliseconds: 500));
      first.value = 1;
      second.value = 101;
      await tester.pump(const Duration(milliseconds: 500));

      firstNode.requestFocus();
      await tester.pump();
      expect(UndoManager.client, same(firstKey.currentState));
      UndoManager.client!.handlePlatformUndo(UndoDirection.undo);
      expect((first.value, second.value), (0, 101));

      secondNode.requestFocus();
      await tester.pump();
      final oldSecond = secondKey.currentState!;
      expect(UndoManager.client, same(oldSecond));
      UndoManager.client!.handlePlatformUndo(UndoDirection.undo);
      expect((first.value, second.value), (0, 100));

      await tester.pumpWidget(scene(keepSecond: false));
      expect(UndoManager.client, isNot(same(oldSecond)));
      firstNode.requestFocus();
      await tester.pump();
      expect(UndoManager.client, same(firstKey.currentState));
      UndoManager.client!.handlePlatformUndo(UndoDirection.redo);
      expect((first.value, second.value), (1, 100));
    },
  );
}
