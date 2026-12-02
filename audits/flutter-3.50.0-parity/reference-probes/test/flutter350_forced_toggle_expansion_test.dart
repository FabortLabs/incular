import 'dart:ui' show Tristate;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final forced in [false, true]) {
    testWidgets('Preserve expansion and toggle, forced: $forced', (tester) async {
      final handle = tester.ensureSemantics();
      const key = ValueKey('probe');
      final steps = <(List<bool?>, Tristate)>[
        ([false, null], Tristate.isFalse),
        ([true, null], Tristate.isTrue),
        ([null, null], Tristate.none),
        if (forced) ...[
          ([true, false], Tristate.isTrue),
          ([false, true], Tristate.isTrue),
        ],
      ];
      int? id;
      for (final (values, expected) in steps) {
        await tester.pumpWidget(Directionality(
          textDirection: TextDirection.ltr,
          child: forced
              ? MergeSemantics(
                  key: key,
                  child: Stack(fit: StackFit.expand, children: [
                    Semantics(label: 'section'),
                    for (final value in values)
                      Semantics(expanded: value, toggled: value),
                  ]),
                )
              : Semantics(
                  key: key, container: true, label: 'section',
                  expanded: values.first, toggled: values.first,
                ),
        ));
        final node = tester.getSemantics(find.byKey(key));
        id ??= node.id;
        expect(node.id, id);
        final data = node.getSemanticsData();
        expect(data.label, 'section');
        expect(data.flagsCollection.isExpanded, expected);
        expect(data.flagsCollection.isToggled, expected);
      }
      handle.dispose();
    });
  }
}
