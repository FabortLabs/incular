import 'package:flutter/animation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('TreeSliver uses bounceIn over the configured 500 ms', (tester) async {
    final branch = TreeSliverNode(
      'Second',
      expanded: true,
      children: [TreeSliverNode('alpha'), TreeSliverNode('beta'), TreeSliverNode('kappa')],
    );
    final controller = TreeSliverController();
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          clipBehavior: Clip.none,
          slivers: [
            TreeSliver<String>(
              tree: [TreeSliverNode('First'), branch, TreeSliverNode('Third')],
              controller: controller,
              toggleAnimationStyle: const AnimationStyle(
                curve: Curves.bounceIn,
                duration: Duration(milliseconds: 500),
              ),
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
    controller.collapseNode(branch);
    await tester.pump();

    final rows = ['alpha', 'beta', 'kappa'].map((s) => find.byKey(ValueKey<String>(s))).toList();
    Iterable<int> positions() => rows.map((row) => tester.getTopLeft(row).dy.floor());
    await tester.pump(const Duration(milliseconds: 200));
    expect(positions(), [-30, 10, 50]);
    await tester.pump(const Duration(milliseconds: 200));
    expect(positions(), [-33, 7, 47]);
    await tester.pumpAndSettle();
    expect(rows.first, findsNothing);
  });
}
