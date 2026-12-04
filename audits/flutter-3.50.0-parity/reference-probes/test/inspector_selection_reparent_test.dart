import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Inspector selection survives moving its live subtree', (
    tester,
  ) async {
    final branch = GlobalKey();
    final service = WidgetInspectorService.instance;
    addTearDown(service.selection.clear);
    Widget tree(int step) {
      final content = KeyedSubtree(
        key: branch,
        child: const Column(
          children: [Text('Retained descendant'), SizedBox(height: 10)],
        ),
      );
      return Directionality(
        textDirection: TextDirection.ltr,
        child: Column(
          children: [
            if (step == 0)
              Padding(padding: const EdgeInsets.all(9), child: content)
            else if (step == 1)
              Align(alignment: Alignment.topLeft, child: content)
            else
              const Text('Replacement'),
          ],
        ),
      );
    }

    await tester.pumpWidget(tree(0));
    final oldAncestor = tester.element(find.byType(Padding));
    final leaf = tester.element(find.text('Retained descendant'));
    final render = leaf.renderObject;
    final before = tester.getTopLeft(find.text('Retained descendant'));
    expect(service.setSelection(leaf), isTrue);
    expect(service.selection.currentElement, same(leaf));

    await tester.pumpWidget(tree(1));
    expect(oldAncestor.mounted, isFalse);
    expect(tester.element(find.text('Retained descendant')), same(leaf));
    expect(service.selection.currentElement, same(leaf));
    expect(service.selection.current, same(render));
    expect(tester.getTopLeft(find.text('Retained descendant')), isNot(before));
    final newAncestors = <Element>[];
    leaf.visitAncestorElements((ancestor) {
      newAncestors.add(ancestor);
      return true;
    });
    expect(newAncestors, contains(tester.element(find.byType(Align))));
    expect(newAncestors, isNot(contains(oldAncestor)));

    await tester.pumpWidget(tree(2));
    expect(leaf.mounted, isFalse);
    expect(service.selection.currentElement, isNull);
    expect(service.selection.current, isNull);
  });
}
