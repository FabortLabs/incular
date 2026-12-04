import 'dart:ui' show SemanticsFlag;

import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const boundary = ValueKey<String>('boundary');

void main() {
  testWidgets('compatible expanded and toggled fragments merge', (
    WidgetTester tester,
  ) async {
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Semantics(
          key: boundary,
          container: true,
          child: Column(
            children: <Widget>[
              Semantics(
                label: 'closed',
                expanded: false,
                child: const SizedBox(width: 120, height: 20),
              ),
              Semantics(
                label: 'on',
                toggled: true,
                child: const SizedBox(width: 120, height: 20),
              ),
            ],
          ),
        ),
      ),
    );
    final SemanticsData data =
        tester.getSemantics(find.byKey(boundary)).getSemanticsData();
    expect(data.label, 'closed\non');
    expect(data.hasFlag(SemanticsFlag.hasExpandedState), isTrue);
    expect(data.hasFlag(SemanticsFlag.isExpanded), isFalse);
    expect(data.hasFlag(SemanticsFlag.hasToggledState), isTrue);
    expect(data.hasFlag(SemanticsFlag.isToggled), isTrue);
  });

  for (final bool expanded in <bool>[true, false]) {
    testWidgets('repeated ${expanded ? 'expanded' : 'toggle'} state forks', (
      WidgetTester tester,
    ) async {
      Widget child(String label, bool value) => Semantics(
        label: label,
        expanded: expanded ? value : null,
        toggled: expanded ? null : value,
        child: const SizedBox(width: 120, height: 20),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Semantics(
            key: boundary,
            container: true,
            child: Column(
              children: <Widget>[child('first', false), child('second', true)],
            ),
          ),
        ),
      );
      final SemanticsNode root = tester.getSemantics(find.byKey(boundary));
      final List<SemanticsData> children = <SemanticsData>[];
      root.visitChildren((SemanticsNode node) {
        children.add(node.getSemanticsData());
        return true;
      });
      expect(children.map((SemanticsData node) => node.label), [
        'first',
        'second',
      ]);
      final SemanticsFlag hasFlag = expanded
          ? SemanticsFlag.hasExpandedState
          : SemanticsFlag.hasToggledState;
      final SemanticsFlag activeFlag = expanded
          ? SemanticsFlag.isExpanded
          : SemanticsFlag.isToggled;
      expect(
        children.map((SemanticsData node) => node.hasFlag(hasFlag)),
        [true, true],
      );
      expect(
        children.map((SemanticsData node) => node.hasFlag(activeFlag)),
        [false, true],
      );
    });
  }
}
