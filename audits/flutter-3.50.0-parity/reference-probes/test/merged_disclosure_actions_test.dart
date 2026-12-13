import 'dart:ui' show SemanticsAction;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('merged disclosure calls the current descendant', (tester) async {
    final handle = tester.ensureSemantics();
    try {
      const key = ValueKey('merge');
      final calls = <String>[];
      Widget scene(bool? expanded, int version, bool blocked) => Directionality(
        textDirection: TextDirection.ltr,
        child: MergeSemantics(
          key: key,
          child: Row(
            children: [
              Semantics(
                label: 'options',
                child: const SizedBox.square(dimension: 20),
              ),
              Semantics(
                expanded: expanded,
                blockUserActions: blocked,
                onExpand: expanded == false
                    ? () => calls.add('$version expand')
                    : null,
                onCollapse: expanded == true
                    ? () => calls.add('$version collapse')
                    : null,
                child: const SizedBox.square(dimension: 20),
              ),
            ],
          ),
        ),
      );
      final SemanticsOwner owner = tester.binding.pipelineOwner.semanticsOwner!;
      int? id;
      for (final (expanded, version, blocked) in [
        (false, 1, false),
        (false, 2, false),
        (false, 3, true),
        (true, 4, false),
        (null, 5, false),
      ]) {
        await tester.pumpWidget(scene(expanded, version, blocked));
        final node = tester.getSemantics(find.byKey(key));
        id ??= node.id;
        expect(node.id, id);
        final data = node.getSemanticsData();
        expect(data.label, 'options');
        expect(data.flagsCollection.isExpanded.toBoolOrNull(), expanded);
        expect(
          data.hasAction(SemanticsAction.expand),
          expanded == false && !blocked,
        );
        expect(
          data.hasAction(SemanticsAction.collapse),
          expanded == true && !blocked,
        );
        // Native assistive clients are not offered an action in the blocked state.
        if (!blocked) {
          owner.performAction(node.id, SemanticsAction.expand);
          owner.performAction(node.id, SemanticsAction.collapse);
        }
      }
      expect(calls, ['1 expand', '2 expand', '4 collapse']);
    } finally {
      handle.dispose();
    }
  });
}
