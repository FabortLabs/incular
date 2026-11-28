import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('focus shares multiple default gesture actions with the label', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final focus = FocusNode();
    addTearDown(focus.dispose);
    const labelKey = ValueKey('gesture label');
    final actions = <String>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: FocusableActionDetector(
          focusNode: focus,
          child: GestureDetector(
            onTap: () => actions.add('tap'),
            onLongPress: () => actions.add('long press'),
            child: const Text('Gesture label', key: labelKey),
          ),
        ),
      ),
    );

    final node = tester.getSemantics(find.byKey(labelKey));
    final data = node.getSemanticsData();
    expect(data.label, 'Gesture label');
    expect(data.hasAction(SemanticsAction.focus), isTrue);
    expect(data.hasAction(SemanticsAction.tap), isTrue);
    expect(data.hasAction(SemanticsAction.longPress), isTrue);
    final owner = tester.binding.pipelineOwner.semanticsOwner!;
    owner.performAction(node.id, SemanticsAction.focus);
    owner.performAction(node.id, SemanticsAction.tap);
    owner.performAction(node.id, SemanticsAction.longPress);
    await tester.pump();
    expect(focus.hasPrimaryFocus, isTrue);
    expect(actions, ['tap', 'long press']);
    semantics.dispose();
  });
}
