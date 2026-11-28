import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a simple gesture announces the label and tap without a focus stop', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    const labelKey = ValueKey('control label');
    var taps = 0;

    Widget build({required bool excluded}) => Directionality(
      textDirection: TextDirection.rtl,
      child: Center(
        child: GestureDetector(
          excludeFromSemantics: excluded,
          onTap: () => taps++,
          child: const Text('Control', key: labelKey),
        ),
      ),
    );

    await tester.pumpWidget(build(excluded: false));
    final label = find.byKey(labelKey);
    final node = tester.getSemantics(label);
    final data = node.getSemanticsData();
    expect(data.label, 'Control');
    expect(data.textDirection, TextDirection.rtl);
    expect(data.hasAction(SemanticsAction.tap), isTrue);
    expect(data.hasAction(SemanticsAction.focus), isFalse);
    final owner = tester.binding.pipelineOwner.semanticsOwner!;
    owner.performAction(node.id, SemanticsAction.tap);
    expect(taps, 1);

    await tester.pumpWidget(build(excluded: true));
    final excluded = tester.getSemantics(label).getSemanticsData();
    expect(excluded.label, 'Control');
    expect(excluded.hasAction(SemanticsAction.tap), isFalse);
    expect(excluded.hasAction(SemanticsAction.focus), isFalse);
    await tester.tap(label);
    expect(taps, 2, reason: 'exclusion only changes accessibility');
    semantics.dispose();
  });
}
