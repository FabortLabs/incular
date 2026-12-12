import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Grid scroll owner announces only the configured child count', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      const grid = SliverGridDelegateWithFixedCrossAxisCount(crossAxisCount: 2);
      final children = List<Widget>.generate(3, (index) => Text('tile $index'));
      for (final (view, expected) in [
        (GridView.count(crossAxisCount: 2, children: children), 3),
        (
          GridView.count(
            crossAxisCount: 2,
            children: children,
            semanticChildCount: 2,
          ),
          2,
        ),
        (
          GridView.custom(
            gridDelegate: grid,
            childrenDelegate: SliverChildListDelegate(children),
          ),
          null,
        ),
        (
          GridView.custom(
            gridDelegate: grid,
            semanticChildCount: 2,
            childrenDelegate: SliverChildListDelegate(children),
          ),
          2,
        ),
        (
          GridView.builder(
            gridDelegate: grid,
            itemBuilder: (_, index) =>
                index < children.length ? children[index] : null,
          ),
          null,
        ),
        (
          GridView.builder(
            gridDelegate: grid,
            semanticChildCount: 2,
            itemBuilder: (_, index) =>
                index < children.length ? children[index] : null,
          ),
          2,
        ),
      ]) {
        await tester.pumpWidget(
          Directionality(textDirection: TextDirection.ltr, child: view),
        );
        final owners = <SemanticsData>[];
        void visit(SemanticsNode node) {
          final data = node.getSemanticsData();
          if (data.scrollPosition != null) owners.add(data);
          node.visitChildren((child) {
            visit(child);
            return true;
          });
        }

        visit(tester.getSemantics(find.byType(Scrollable)));
        expect(owners.single.scrollChildCount, expected);
        expect(owners.single.scrollIndex, 0);
      }
    } finally {
      handle.dispose();
    }
  });

  testWidgets('Mounted GridView clears and restores the scroll index', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      int? ownerId;
      for (final enabled in [true, false, true]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: GridView.count(
              crossAxisCount: 2,
              addSemanticIndexes: enabled,
              children: List<Widget>.generate(3, (index) {
                return Semantics(
                  container: true,
                  label: 'tile $index',
                  child: const SizedBox(),
                );
              }),
            ),
          ),
        );
        final labels = <String>{};
        final owners = <SemanticsNode>[];
        void visit(SemanticsNode node) {
          final data = node.getSemanticsData();
          if (data.scrollChildCount == 3) {
            owners.add(node);
          }
          if (data.label.startsWith('tile ')) {
            labels.add(data.label);
          }
          node.visitChildren((child) {
            visit(child);
            return true;
          });
        }

        visit(tester.getSemantics(find.byType(Scrollable)));
        expect(labels, {'tile 0', 'tile 1', 'tile 2'});
        final owner = owners.single;
        ownerId ??= owner.id;
        expect(owner.id, ownerId);
        expect(owner.getSemanticsData().scrollIndex, enabled ? 0 : null);
      }
    } finally {
      handle.dispose();
    }
  });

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
