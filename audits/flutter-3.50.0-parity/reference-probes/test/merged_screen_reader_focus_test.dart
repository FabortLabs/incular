import 'dart:ui' show SemanticsAction, SemanticsFlag;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('merged screen-reader focus reaches the active descendant', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      final owner = tester.binding.pipelineOwner.semanticsOwner!;
      final calls = <String>[];
      final taps = <int>[];
      int? id;
      for (final (version, registered, blocked, outerBlocked) in [
        (1, true, false, false),
        (2, true, false, false),
        (3, true, true, false),
        (4, true, false, true),
        (5, false, false, false),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Semantics(
              blockUserActions: outerBlocked,
              child: MergeSemantics(
                child: Row(
                  children: [
                    Semantics(
                      label: 'group',
                      onTap: () => taps.add(version),
                      child: const SizedBox(width: 25, height: 20),
                    ),
                    Semantics(
                      label: 'control',
                      blockUserActions: blocked,
                      onDidGainAccessibilityFocus: registered
                          ? () => calls.add('$version gain')
                          : null,
                      onDidLoseAccessibilityFocus: registered
                          ? () => calls.add('$version lose')
                          : null,
                      child: const SizedBox(width: 25, height: 20),
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
        final node = tester.getSemantics(find.byType(MergeSemantics));
        id ??= node.id;
        expect(node.id, id);
        final data = node.getSemanticsData();
        expect(data.label, 'group\ncontrol');
        expect(data.hasFlag(SemanticsFlag.isFocused), isFalse);
        for (final action in [
          SemanticsAction.didGainAccessibilityFocus,
          SemanticsAction.didLoseAccessibilityFocus,
        ]) {
          expect(data.hasAction(action), registered);
          owner.performAction(node.id, action);
          expect(
            node.getSemanticsData().hasFlag(SemanticsFlag.isFocused),
            isFalse,
          );
        }
        expect(data.hasAction(SemanticsAction.tap), !outerBlocked);
        owner.performAction(node.id, SemanticsAction.tap);
      }
      expect(taps, [1, 2, 3, 5]);
      expect(calls, [
        '1 gain',
        '1 lose',
        '2 gain',
        '2 lose',
        '3 gain',
        '3 lose',
        '4 gain',
        '4 lose',
      ]);
    } finally {
      handle.dispose();
    }
  });
}
