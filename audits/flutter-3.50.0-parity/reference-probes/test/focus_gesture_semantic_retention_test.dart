import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a retained focus and tap node reads current label and callback', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    final focus = FocusNode();
    addTearDown(focus.dispose);
    const labelKey = ValueKey('label');
    var activated = 0;

    Widget build(String label, int value) => Directionality(
      textDirection: TextDirection.rtl,
      child: FocusableActionDetector(
        focusNode: focus,
        child: GestureDetector(
          onTap: () => activated = value,
          child: Text(label, key: labelKey),
        ),
      ),
    );

    await tester.pumpWidget(build('before', 1));
    final owner = tester.binding.pipelineOwner.semanticsOwner!;
    final id = tester.getSemantics(find.byKey(labelKey)).id;
    var data = tester.getSemantics(find.byKey(labelKey)).getSemanticsData();
    expect(data.label, 'before');
    expect(data.textDirection, TextDirection.rtl);
    expect(data.hasAction(SemanticsAction.focus), isTrue);
    expect(data.hasAction(SemanticsAction.tap), isTrue);
    owner.performAction(id, SemanticsAction.focus);
    await tester.pump();
    expect(focus.hasPrimaryFocus, isTrue);
    owner.performAction(id, SemanticsAction.tap);
    expect(activated, 1);

    await tester.pumpWidget(build('after', 2));
    final retained = tester.getSemantics(find.byKey(labelKey));
    data = retained.getSemanticsData();
    expect(retained.id, id);
    expect(data.label, 'after');
    expect(focus.hasPrimaryFocus, isTrue);
    expect(data.hasAction(SemanticsAction.focus), isTrue);
    expect(data.hasAction(SemanticsAction.tap), isTrue);
    owner.performAction(id, SemanticsAction.tap);
    expect(activated, 2);
    handle.dispose();
  });
}
