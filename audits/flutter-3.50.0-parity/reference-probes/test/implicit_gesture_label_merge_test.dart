import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('ordinary gesture actions merge into their label unless explicit or conflicting', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    const key = ValueKey<String>('label');
    var first = 0;
    var second = 0;
    Widget detector(VoidCallback callback) => GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: callback,
      child: const SizedBox.square(dimension: 35),
    );
    Widget scene({bool explicit = false, bool conflict = false}) => Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: Semantics(
          key: key,
          container: true,
          explicitChildNodes: explicit,
          label: 'Save changes',
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [detector(() => first++), if (conflict) detector(() => second++)],
          ),
        ),
      ),
    );
    await tester.pumpWidget(scene());
    final owner = tester.binding.pipelineOwner.semanticsOwner!;
    final original = tester.getSemantics(find.byKey(key));
    expect(original.label, 'Save changes');
    expect(original.childrenCount, 0);
    expect(original.getSemanticsData().hasAction(SemanticsAction.tap), isTrue);
    owner.performAction(original.id, SemanticsAction.tap);
    expect(first, 1);
    for (final conflict in [false, true]) {
      await tester.pumpWidget(scene(explicit: !conflict, conflict: conflict));
      final node = tester.getSemantics(find.byKey(key));
      expect(node, same(original));
      expect(node.label, 'Save changes');
      expect(node.getSemanticsData().hasAction(SemanticsAction.tap), isFalse);
      expect(node.childrenCount, conflict ? 2 : 1);
      node.visitChildren((child) {
        expect(child.getSemanticsData().hasAction(SemanticsAction.tap), isTrue);
        owner.performAction(child.id, SemanticsAction.tap);
        return true;
      });
    }
    expect(first, 3);
    expect(second, 1);
    handle.dispose();
  });
}
