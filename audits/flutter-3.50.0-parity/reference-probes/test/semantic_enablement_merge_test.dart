import 'dart:ui' show SemanticsFlag;

import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const boundary = ValueKey<String>('enabled boundary');

void main() {
  testWidgets('explicit enablement merges, conflicts, and merges again', (
    WidgetTester tester,
  ) async {
    Widget first(bool enabled) => Semantics(
      label: 'First',
      enabled: enabled,
      child: const SizedBox(height: 20, width: 120),
    );
    Widget second(bool? enabled) => Semantics(
      label: 'Second',
      enabled: enabled,
      toggled: false,
      child: const SizedBox(height: 20, width: 120),
    );
    Future<SemanticsNode> publish(bool firstEnabled, bool? secondEnabled) async {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Semantics(
            key: boundary,
            container: true,
            child: Column(
              children: <Widget>[first(firstEnabled), second(secondEnabled)],
            ),
          ),
        ),
      );
      return tester.getSemantics(find.byKey(boundary));
    }

    var node = await publish(false, null);
    final int id = node.id;
    var data = node.getSemanticsData();
    expect(data.label, 'First\nSecond');
    expect(data.hasFlag(SemanticsFlag.hasEnabledState), isTrue);
    expect(data.hasFlag(SemanticsFlag.isEnabled), isFalse);
    expect(data.hasFlag(SemanticsFlag.hasToggledState), isTrue);

    node = await publish(false, true);
    expect(node.id, id);
    expect(node.getSemanticsData().hasFlag(SemanticsFlag.hasEnabledState), isFalse);
    final List<SemanticsData> children = <SemanticsData>[];
    node.visitChildren((SemanticsNode child) {
      children.add(child.getSemanticsData());
      return true;
    });
    expect(children.map((SemanticsData value) => value.label), ['First', 'Second']);
    expect(
      children.map((SemanticsData value) => value.hasFlag(SemanticsFlag.isEnabled)),
      [false, true],
    );

    node = await publish(true, null);
    expect(node.id, id);
    data = node.getSemanticsData();
    expect(data.label, 'First\nSecond');
    expect(data.hasFlag(SemanticsFlag.hasEnabledState), isTrue);
    expect(data.hasFlag(SemanticsFlag.isEnabled), isTrue);
  });
}
