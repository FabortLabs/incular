import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final animated in [false, true]) {
    testWidgets(
      'fading a list keeps its accessibility collection count animated=$animated',
      (tester) async {
        const count = 12;
        final list = SliverFixedExtentList.builder(
          itemCount: count,
          itemExtent: 40,
          itemBuilder: (_, index) => Text('Entry $index'),
        );
        final sliver = animated
            ? SliverAnimatedOpacity(
                opacity: 0.5,
                duration: const Duration(milliseconds: 120),
                sliver: list,
              )
            : SliverOpacity(opacity: 0.5, sliver: list);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 300,
                height: 120,
                child: CustomScrollView(
                  semanticChildCount: count,
                  slivers: [sliver],
                ),
              ),
            ),
          ),
        );
        final root =
            tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!;
        final collectionSizes = <int>[];
        final firstIndexes = <int?>[];
        bool visit(SemanticsNode node) {
          if (node.scrollChildCount case final int size) {
            collectionSizes.add(size);
          }
          if (node.label == 'Entry 0') {
            firstIndexes.add(node.indexInParent);
          }
          node.visitChildren(visit);
          return true;
        }

        visit(root);
        expect(collectionSizes, [count]);
        expect(firstIndexes, [0]);
      },
    );
  }
}
