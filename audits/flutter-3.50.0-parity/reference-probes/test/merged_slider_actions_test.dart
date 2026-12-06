import 'dart:ui' show SemanticsAction, SpellOutStringAttribute, TextRange;

import 'package:flutter/semantics.dart' show AttributedString;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a merged slider announces and changes the live value', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      const key = ValueKey('merge');
      final owner = tester.binding.pipelineOwner.semanticsOwner!;
      AttributedString spoken(int value, int start, int end) =>
          AttributedString(
            '$value%',
            attributes: [
              SpellOutStringAttribute(
                range: TextRange(start: start, end: end),
              ),
            ],
          );
      var level = 40;
      int? id;
      for (final (value, blocked, action) in [
        (40, false, SemanticsAction.increase),
        (50, false, SemanticsAction.decrease),
        (40, true, SemanticsAction.increase),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MergeSemantics(
              key: key,
              child: Row(
                children: [
                  Semantics(
                    label: 'Volume',
                    child: const SizedBox(width: 25, height: 20),
                  ),
                  Semantics(
                    slider: true,
                    attributedValue: spoken(level, 0, 2),
                    attributedIncreasedValue: spoken(level + 10, 1, 2),
                    attributedDecreasedValue: spoken(level - 10, 0, 1),
                    blockUserActions: blocked,
                    onIncrease: () => level += 10,
                    onDecrease: () => level -= 10,
                    child: const SizedBox(width: 25, height: 20),
                  ),
                ],
              ),
            ),
          ),
        );
        final node = tester.getSemantics(find.byKey(key));
        id ??= node.id;
        expect(node.id, id);
        final data = node.getSemanticsData();
        expect(data.label, 'Volume');
        expect(data.flagsCollection.isSlider, isTrue);
        expect(data.value, '$value%');
        expect(data.increasedValue, '${value + 10}%');
        expect(data.decreasedValue, '${value - 10}%');
        expect(
          data.attributedValue.attributes.single.range,
          const TextRange(start: 0, end: 2),
        );
        expect(
          data.attributedIncreasedValue.attributes.single.range,
          const TextRange(start: 1, end: 2),
        );
        expect(
          data.attributedDecreasedValue.attributes.single.range,
          const TextRange(start: 0, end: 1),
        );
        expect(data.hasAction(SemanticsAction.increase), !blocked);
        expect(data.hasAction(SemanticsAction.decrease), !blocked);
        if (!blocked) {
          owner.performAction(node.id, action);
        }
      }
      expect(level, 40);
    } finally {
      handle.dispose();
    }
  });
}
