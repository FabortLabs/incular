import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('raw button absorbs compatible text but preserves explicit children', (tester) async {
    final handle = tester.ensureSemantics();
    const key = ValueKey<String>('button');
    var taps = 0;
    Widget scene(String label, {bool explicit = false}) {
      return Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: Semantics(
            key: key,
            container: true,
            explicitChildNodes: explicit,
            button: true,
            onTap: () => taps++,
            child: Text(label),
          ),
        ),
      );
    }

    await tester.pumpWidget(scene('Save draft'));
    final SemanticsNode original = tester.getSemantics(find.byKey(key));
    final owner = tester.binding.pipelineOwner.semanticsOwner!;
    for (final label in ['Save draft', 'Save changes']) {
      await tester.pumpWidget(scene(label));
      final SemanticsNode button = tester.getSemantics(find.byKey(key));
      final data = button.getSemanticsData();
      expect(button, same(original));
      expect(data.label, label);
      expect(data.hasFlag(SemanticsFlag.isButton), isTrue);
      expect(data.hasAction(SemanticsAction.tap), isTrue);
      expect(button.childrenCount, 0);
      owner.performAction(button.id, SemanticsAction.tap);
    }
    expect(taps, 2);

    await tester.pumpWidget(scene('Save changes', explicit: true));
    final SemanticsNode button = tester.getSemantics(find.byKey(key));
    final SemanticsNode text = tester.getSemantics(find.text('Save changes'));
    expect(button, same(original));
    expect(button.label, isEmpty);
    expect(button.childrenCount, 1);
    expect(text.parent, same(button));
    expect(text.label, 'Save changes');
    expect(text.getSemanticsData().hasAction(SemanticsAction.tap), isFalse);
    owner.performAction(button.id, SemanticsAction.tap);
    expect(taps, 3);
    handle.dispose();
  });
}
