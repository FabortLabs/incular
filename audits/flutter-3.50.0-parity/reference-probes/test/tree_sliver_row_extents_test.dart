import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

List<TreeSliverNode<String>> _roots() => [
  TreeSliverNode('First'),
  TreeSliverNode('Second', children: [TreeSliverNode('alpha')]),
  TreeSliverNode(
    'Third',
    expanded: true,
    children: [TreeSliverNode('gamma'), TreeSliverNode('delta'), TreeSliverNode('epsilon')],
  ),
  TreeSliverNode('Fourth'),
];

void main() {
  testWidgets('tree rows use heights smaller than the forty-pixel default', (tester) async {
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          slivers: [
            TreeSliver<String>(
              tree: _roots(),
              treeNodeBuilder: (_, node, _) =>
                  SizedBox(key: ValueKey<String>(node.content.toString())),
              treeRowExtentBuilder: (_, _) => 20,
            ),
          ],
        ),
      ),
    );

    const keys = ['First', 'Second', 'Third', 'gamma', 'delta', 'epsilon', 'Fourth'];
    for (var i = 0; i < keys.length; ++i) {
      final rect = tester.getRect(find.byKey(ValueKey<String>(keys[i])));
      expect(rect.top, 20.0 * i);
      expect(rect.height, 20.0);
    }
    expect(find.byKey(const ValueKey('alpha')), findsNothing);
  });

  testWidgets('tree row extent callbacks can supply different small row heights', (tester) async {
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          slivers: [
            TreeSliver<String>(
              tree: _roots(),
              treeNodeBuilder: (_, node, _) =>
                  SizedBox(key: ValueKey<String>(node.content.toString())),
              treeRowExtentBuilder: (node, _) => node.content == 'Second' ? 30 : 10,
            ),
          ],
        ),
      ),
    );

    const positions = {
      'First': 0.0,
      'Second': 10.0,
      'Third': 40.0,
      'gamma': 50.0,
      'delta': 60.0,
      'epsilon': 70.0,
      'Fourth': 80.0,
    };
    for (final row in positions.entries) {
      final rect = tester.getRect(find.byKey(ValueKey<String>(row.key)));
      expect(rect.top, row.value);
      expect(rect.height, row.key == 'Second' ? 30.0 : 10.0);
    }
  });
}
