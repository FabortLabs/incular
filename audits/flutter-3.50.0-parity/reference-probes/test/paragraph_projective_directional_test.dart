import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class Registry implements SelectionRegistrar {
  Selectable? value;
  @override
  void add(Selectable selectable) => value = selectable;
  @override
  void remove(Selectable selectable) {
    if (identical(value, selectable)) value = null;
  }
}

void main() {
  testWidgets('directional dx follows the full inverse paragraph transform', (
    tester,
  ) async {
    for (final (name, matrix, ends) in [
      ('flat', Matrix4.identity(), [3, 15, 3]),
      ('perspective', Matrix4.identity()..setEntry(3, 0, 0.01), [6, 18, 6]),
      (
        'opposite perspective',
        Matrix4.identity()..setEntry(3, 0, -0.01),
        [2, 14, 2],
      ),
      (
        'depth mixing',
        Matrix4.identity()
          ..setEntry(0, 2, 1)
          ..setEntry(2, 0, 0.5),
        [6, 18, 6],
      ),
    ]) {
      final registry = Registry();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: Transform(
              transform: matrix,
              child: RichText(
                text: const TextSpan(
                  text: 'how are you\nI am fine\nThank you',
                  style: TextStyle(fontSize: 14),
                ),
                selectionRegistrar: registry,
                selectionColor: const Color(0x80808080),
              ),
            ),
          ),
        ),
      );
      final selectable = registry.value!;
      expect(
        selectable.dispatchSelectionEvent(
          const SelectWordSelectionEvent(globalPosition: Offset(20, 7)),
        ),
        SelectionResult.end,
      );
      expect(selectable.getSelection()?.startOffset, 0);
      expect(selectable.getSelection()?.endOffset, 3);
      final results = [
        SelectionExtendDirection.forward,
        SelectionExtendDirection.nextLine,
        SelectionExtendDirection.previousLine,
      ];
      for (final (i, direction) in results.indexed) {
        expect(
          selectable.dispatchSelectionEvent(
            DirectionallyExtendSelectionEvent(
              dx: 45,
              isEnd: true,
              direction: direction,
            ),
          ),
          SelectionResult.end,
        );
        expect(selectable.getSelection()?.startOffset, 0);
        expect(
          selectable.getSelection()?.endOffset,
          ends[i],
          reason: '$name $direction',
        );
      }
    }
  });
}
