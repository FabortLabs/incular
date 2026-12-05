import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Grid tile indexes respect built-in and delegate opt-outs', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      const grid = SliverGridDelegateWithFixedCrossAxisCount(crossAxisCount: 2);
      Widget tile(int index) => Semantics(
        container: true,
        label: 'tile $index',
        child: const SizedBox(),
      );
      Widget explicitTile(int index) => index == 2
          ? IndexedSemantics(index: 42, child: tile(index))
          : tile(index);

      Future<Map<String, int?>> indexes(Widget view) async {
        await tester.pumpWidget(
          Directionality(textDirection: TextDirection.ltr, child: view),
        );
        final found = <String, int?>{};
        void visit(SemanticsNode node, [int? inherited]) {
          final index = node.indexInParent ?? inherited;
          final name = node.getSemanticsData().label;
          if (name.startsWith('tile ')) {
            found[name] = index;
          }
          node.visitChildren((child) {
            visit(child, index);
            return true;
          });
        }

        visit(tester.getSemantics(find.byType(Scrollable)));
        return found;
      }

      expect(
        await indexes(
          GridView.count(
            crossAxisCount: 2,
            children: List<Widget>.generate(3, tile),
          ),
        ),
        {'tile 0': 0, 'tile 1': 1, 'tile 2': 2},
      );
      for (final view in [
        GridView(
          gridDelegate: grid,
          addSemanticIndexes: false,
          children: List<Widget>.generate(3, explicitTile),
        ),
        GridView.count(
          crossAxisCount: 2,
          addSemanticIndexes: false,
          children: List<Widget>.generate(3, explicitTile),
        ),
        GridView.extent(
          maxCrossAxisExtent: 400,
          addSemanticIndexes: false,
          children: List<Widget>.generate(3, explicitTile),
        ),
        GridView.builder(
          gridDelegate: grid,
          itemCount: 3,
          addSemanticIndexes: false,
          itemBuilder: (_, index) => explicitTile(index),
        ),
        GridView.custom(
          gridDelegate: grid,
          childrenDelegate: SliverChildListDelegate(
            List<Widget>.generate(3, explicitTile),
            addSemanticIndexes: false,
          ),
        ),
      ]) {
        expect(await indexes(view), {
          'tile 0': null,
          'tile 1': null,
          'tile 2': 42,
        });
      }
      expect(
        await indexes(
          GridView.custom(
            gridDelegate: grid,
            childrenDelegate: SliverChildBuilderDelegate(
              (_, index) => tile(index),
              childCount: 3,
              semanticIndexOffset: 7,
              semanticIndexCallback: (_, index) =>
                  index.isEven ? index ~/ 2 : null,
            ),
          ),
        ),
        {'tile 0': 7, 'tile 1': null, 'tile 2': 8},
      );
    } finally {
      handle.dispose();
    }
  });
}
