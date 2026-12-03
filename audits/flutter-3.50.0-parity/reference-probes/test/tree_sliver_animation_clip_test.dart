import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Future<(TreeSliverController, TreeSliverNode<String>, TreeSliverNode<String>)> _mountTree(
  WidgetTester tester,
) async {
  final second = TreeSliverNode(
    'Second',
    children: [
      TreeSliverNode('alpha', children: [TreeSliverNode('uno')]),
      TreeSliverNode('beta'),
      TreeSliverNode('kappa'),
    ],
  );
  final controller = TreeSliverController();
  final nodes = [
    TreeSliverNode('First'),
    second,
    TreeSliverNode(
      'Third',
      expanded: true,
      children: [TreeSliverNode('gamma'), TreeSliverNode('delta'), TreeSliverNode('epsilon')],
    ),
    TreeSliverNode('Fourth'),
  ];
  await tester.pumpWidget(
    Directionality(
      textDirection: TextDirection.ltr,
      child: CustomScrollView(
        clipBehavior: Clip.none,
        slivers: [
          TreeSliver<String>(
            tree: nodes,
            controller: controller,
            treeNodeBuilder: (_, node, _) => ColoredBox(
              key: ValueKey<String>(node.content.toString()),
              color: const Color(0xffffffff),
            ),
          ),
        ],
      ),
    ),
  );
  await tester.pump();
  return (controller, second, nodes[2]);
}

void main() {
  testWidgets('expansion clips a moving segment below the parent row', (tester) async {
    final (controller, second, _) = await _mountTree(tester);
    final sliver = find.byType(TreeSliver<String>);
    double y(String row) => tester.getTopLeft(find.byKey(ValueKey<String>(row))).dy;

    expect(sliver, isNot(paints..clipRect()));
    controller.expandNode(second);
    await tester.pump();
    expect([y('beta'), y('kappa'), y('Third')], [0, 40, 80]);
    expect(sliver, paints..clipRect(rect: const Rect.fromLTRB(0, 80, 800, 280)));

    await tester.pump(const Duration(milliseconds: 50));
    expect([y('alpha'), y('beta'), y('kappa'), y('Third')].map((value) => value.round()), [
      0,
      40,
      80,
      120,
    ]);
    expect(sliver, paints..clipRect(rect: const Rect.fromLTRB(0, 80, 800, 320)));

    await tester.pumpAndSettle();
    expect([y('alpha'), y('beta'), y('kappa'), y('Third')], [80, 120, 160, 200]);
    expect(sliver, isNot(paints..clipRect()));
  });

  testWidgets('a delayed first frame starts the segment at zero elapsed time', (tester) async {
    final (controller, second, _) = await _mountTree(tester);
    final sliver = find.byType(TreeSliver<String>);
    double y(String row) => tester.getTopLeft(find.byKey(ValueKey<String>(row))).dy;

    controller.expandNode(second);
    await tester.pump(const Duration(milliseconds: 50));
    expect([y('beta'), y('kappa'), y('Third')], [0, 40, 80]);
    expect(sliver, paints..clipRect(rect: const Rect.fromLTRB(0, 80, 800, 280)));

    await tester.pump(const Duration(milliseconds: 50));
    expect([y('alpha'), y('beta'), y('kappa'), y('Third')].map((value) => value.round()), [
      0, 40, 80, 120,
    ]);
    expect(sliver, paints..clipRect(rect: const Rect.fromLTRB(0, 80, 800, 320)));
    await tester.pumpAndSettle();
    expect(y('Third'), 200);
  });

  testWidgets('concurrent tree segments keep their own moving clip', (tester) async {
    final (controller, second, third) = await _mountTree(tester);

    final sliver = find.byType(TreeSliver<String>);
    controller.expandNode(second);
    controller.collapseNode(third);
    await tester.pump();
    expect(
      sliver,
      paints
        ..clipRect(rect: const Rect.fromLTRB(0, 80, 800, 120))
        ..clipRect(rect: const Rect.fromLTRB(0, 120, 800, 280)),
    );
    await tester.pump(const Duration(milliseconds: 50));
    expect(
      sliver,
      paints
        ..clipRect(rect: const Rect.fromLTRB(0, 80, 800, 160))
        ..clipRect(rect: const Rect.fromLTRB(0, 160, 800, 280)),
    );
    await tester.pumpAndSettle();
    expect(sliver, isNot(paints..clipRect()));
  });
}
