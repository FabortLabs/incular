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
      int? id;
      for (final (version, registered, blocked) in [
        (1, true, false),
        (2, true, false),
        (3, true, true),
        (4, false, false),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MergeSemantics(
              child: Row(
                children: [
                  Semantics(
                    label: 'group',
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
      }
      expect(calls, [
        '1 gain',
        '1 lose',
        '2 gain',
        '2 lose',
        '3 gain',
        '3 lose',
      ]);
    } finally {
      handle.dispose();
    }
  });
}
