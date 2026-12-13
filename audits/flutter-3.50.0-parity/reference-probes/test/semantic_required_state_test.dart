import 'dart:ui' show SemanticsFlag;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const key = ValueKey<String>('required state');

void main() {
  testWidgets('required false is distinct from not reporting required state', (
    WidgetTester tester,
  ) async {
    int? nodeId;
    for (final bool? required in <bool?>[null, true, false, null]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Semantics(
            key: key,
            label: 'Field',
            container: true,
            isRequired: required,
            child: const SizedBox.expand(),
          ),
        ),
      );
      final node = tester.getSemantics(find.byKey(key));
      nodeId ??= node.id;
      expect(node.id, nodeId);
      final data = node.getSemanticsData();
      expect(data.hasFlag(SemanticsFlag.hasRequiredState), required != null);
      expect(data.hasFlag(SemanticsFlag.isRequired), required == true);
    }
  });

  for (final bool forceMerge in <bool>[false, true]) {
    testWidgets('merging retains an explicit optional field (forced: $forceMerge)', (
      WidgetTester tester,
    ) async {
      final child = Column(
        children: <Widget>[
          Semantics(
            label: 'Optional',
            isRequired: false,
            child: const SizedBox(height: 20, width: 120),
          ),
          Semantics(
            label: 'Off',
            toggled: false,
            child: const SizedBox(height: 20, width: 120),
          ),
        ],
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: forceMerge
              ? MergeSemantics(key: key, child: child)
              : Semantics(key: key, container: true, child: child),
        ),
      );
      final data = tester.getSemantics(find.byKey(key)).getSemanticsData();
      expect(data.label, 'Optional\nOff');
      expect(data.hasFlag(SemanticsFlag.hasRequiredState), isTrue);
      expect(data.hasFlag(SemanticsFlag.isRequired), isFalse);
      expect(data.hasFlag(SemanticsFlag.hasToggledState), isTrue);
      expect(data.hasFlag(SemanticsFlag.isToggled), isFalse);
    });
  }
}
