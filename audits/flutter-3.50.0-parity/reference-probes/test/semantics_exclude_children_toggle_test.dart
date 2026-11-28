import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('excludeSemantics removes descendants without changing pointer input', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    const parentKey = ValueKey<String>('parent');
    const touchKey = ValueKey<String>('touch target');
    var taps = 0;
    int? parentId;
    for (final exclude in [false, true, false]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: Semantics(
              key: parentKey,
              label: 'label',
              excludeSemantics: exclude,
              child: Semantics(
                container: true,
                label: 'other label',
                onTap: () => taps++,
                child: GestureDetector(
                  key: touchKey,
                  behavior: HitTestBehavior.opaque,
                  excludeFromSemantics: true,
                  onTap: () => taps++,
                  child: const SizedBox.square(dimension: 100),
                ),
              ),
            ),
          ),
        ),
      );
      final SemanticsNode parent = tester.getSemantics(find.byKey(parentKey));
      parentId ??= parent.id;
      expect(parent.id, parentId);
      expect(parent.label, 'label');
      expect(parent.childrenCount, exclude ? 0 : 1);
      parent.visitChildren((node) {
        expect(node.label, 'other label');
        expect(node.getSemanticsData().hasAction(SemanticsAction.tap), isTrue);
        return true;
      });
      await tester.tap(find.byKey(touchKey));
    }
    expect(taps, 3);
    handle.dispose();
  });
}
