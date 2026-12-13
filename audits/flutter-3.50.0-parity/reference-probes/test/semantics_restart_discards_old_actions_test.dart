import 'dart:ui' show SemanticsAction;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Semantics restart drops actions for the old owner before the next frame',
    (tester) async {
      var taps = 0;
      const key = ValueKey('same mounted semantics');
      final firstHandle = tester.ensureSemantics();
      await tester.pumpWidget(
        Center(
          child: Semantics(
            key: key,
            container: true,
            label: 'test1',
            textDirection: TextDirection.ltr,
            onTap: () => taps++,
            child: const SizedBox.square(dimension: 48),
          ),
        ),
      );
      final element = tester.element(find.byKey(key));
      final render = tester.renderObject(find.byKey(key));
      final firstOwner = tester.binding.pipelineOwner.semanticsOwner!;
      final firstId = tester.getSemantics(find.byKey(key)).id;
      firstOwner.performAction(firstId, SemanticsAction.tap);
      expect(taps, 1);

      firstHandle.dispose();
      expect(tester.binding.pipelineOwner.semanticsOwner, isNull);
      expect(tester.binding.hasScheduledFrame, isFalse);
      final secondHandle = tester.ensureSemantics();
      expect(tester.binding.hasScheduledFrame, isTrue);
      final secondOwner = tester.binding.pipelineOwner.semanticsOwner!;
      expect(secondOwner, isNot(same(firstOwner)));
      secondOwner.performAction(firstId, SemanticsAction.tap);
      expect(taps, 1);

      await tester.pump();
      expect(tester.element(find.byKey(key)), same(element));
      expect(tester.renderObject(find.byKey(key)), same(render));
      final secondNode = tester.getSemantics(find.byKey(key));
      expect(secondNode.label, 'test1');
      expect(secondNode.id, isNot(firstId));
      secondOwner.performAction(firstId, SemanticsAction.tap);
      expect(taps, 1);
      secondOwner.performAction(secondNode.id, SemanticsAction.tap);
      expect(taps, 2);
      secondHandle.dispose();
    },
    semanticsEnabled: false,
  );
}
