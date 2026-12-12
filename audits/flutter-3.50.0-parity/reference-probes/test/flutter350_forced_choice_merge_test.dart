import 'dart:ui' show CheckedState, Tristate;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Forced choice merge preserves mixed and selected precedence', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    const key = ValueKey('merged choice');
    for (final reverse in [false, true]) {
      final choices = [
        Semantics(checked: false, selected: false),
        Semantics(checked: true, selected: true),
        Semantics(mixed: true),
      ];
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: MergeSemantics(
            key: key,
            child: Stack(
              fit: StackFit.expand,
              children: reverse ? choices.reversed.toList() : choices,
            ),
          ),
        ),
      );
      final flags = tester
          .getSemantics(find.byKey(key))
          .getSemanticsData()
          .flagsCollection;
      expect(flags.isChecked, CheckedState.mixed);
      expect(flags.isSelected, Tristate.isTrue);
    }
    semantics.dispose();
  });
}
