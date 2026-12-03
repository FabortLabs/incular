import 'dart:ui' show SemanticsAction;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('merged clipboard dispatch uses explicit descendant handlers', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      const key = ValueKey('merge');
      final calls = <String>[];
      final owner = tester.binding.pipelineOwner.semanticsOwner!;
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
              key: key,
              child: Row(
                children: [
                  Semantics(
                    label: 'selection',
                    child: const SizedBox(width: 25, height: 20),
                  ),
                  Semantics(
                    label: 'editable region',
                    blockUserActions: blocked,
                    onCopy: registered
                        ? () => calls.add('$version copy')
                        : null,
                    onCut: registered ? () => calls.add('$version cut') : null,
                    onPaste: registered
                        ? () => calls.add('$version paste')
                        : null,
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
        expect(data.label, 'selection\neditable region');
        for (final action in [
          SemanticsAction.copy,
          SemanticsAction.cut,
          SemanticsAction.paste,
        ]) {
          expect(data.hasAction(action), registered && !blocked);
          if (!blocked) {
            owner.performAction(node.id, action);
          }
        }
      }
      expect(calls, [
        '1 copy',
        '1 cut',
        '1 paste',
        '2 copy',
        '2 cut',
        '2 paste',
      ]);
    } finally {
      handle.dispose();
    }
  });
}
