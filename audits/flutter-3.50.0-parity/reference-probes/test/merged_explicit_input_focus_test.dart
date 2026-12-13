import 'dart:ui' show SemanticsAction;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'merged explicit focus sends a keyboard focus request unless blocked',
    (tester) async {
      final handle = tester.ensureSemantics();
      final focus = FocusNode();
      addTearDown(focus.dispose);
      try {
        final owner = tester.binding.pipelineOwner.semanticsOwner!;
        final calls = <int>[];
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
              child: Column(
                children: [
                  MergeSemantics(
                    child: Row(
                      children: [
                        Semantics(
                          label: 'group',
                          child: const SizedBox(width: 25, height: 20),
                        ),
                        Semantics(
                          label: 'control',
                          focusable: true,
                          blockUserActions: blocked,
                          onFocus: registered
                              ? () {
                                  calls.add(version);
                                  focus.requestFocus();
                                }
                              : null,
                          child: const SizedBox(width: 25, height: 20),
                        ),
                      ],
                    ),
                  ),
                  Focus(
                    focusNode: focus,
                    child: const SizedBox(width: 25, height: 20),
                  ),
                ],
              ),
            ),
          );
          final node = tester.getSemantics(find.byType(MergeSemantics));
          id ??= node.id;
          expect(node.id, id);
          expect(node.getSemanticsData().label, 'group\ncontrol');
          expect(
            node.getSemanticsData().hasAction(SemanticsAction.focus),
            registered && !blocked,
          );
          if (version == 1) {
            expect(focus.hasPrimaryFocus, isFalse);
          }
          owner.performAction(node.id, SemanticsAction.focus);
          await tester.pump();
          expect(focus.hasPrimaryFocus, isTrue);
        }
        expect(calls, [1, 2]);
      } finally {
        handle.dispose();
      }
    },
  );
}
