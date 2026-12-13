import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Custom ListView announces a count only when supplied', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    try {
      for (final count in <int?>[null, 2, null]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: ListView.custom(
              itemExtent: 20,
              semanticChildCount: count,
              childrenDelegate: SliverChildListDelegate(
                List<Widget>.generate(3, (index) => Text('row $index')),
              ),
            ),
          ),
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
        expect(owners.single.scrollChildCount, count);
        expect(owners.single.scrollIndex, 0);
      }
    } finally {
      semantics.dispose();
    }
  });

  testWidgets('Page delegate controls the scroll index after a jump', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    final controller = PageController();
    addTearDown(controller.dispose);
    try {
      Widget page(int index) => Semantics(
        container: true,
        label: 'row $index',
        child: const SizedBox.expand(),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox.square(
              dimension: 100,
              child: PageView.custom(
                controller: controller,
                allowImplicitScrolling: true,
                childrenDelegate: SliverChildListDelegate([
                  page(0),
                  IndexedSemantics(index: 42, child: page(1)),
                  page(2),
                ], addSemanticIndexes: false),
              ),
            ),
          ),
        ),
      );
      for (final (index, expected) in [(0, null), (1, 42), (2, null)]) {
        if (index != 0) {
          controller.jumpToPage(index);
          await tester.pumpAndSettle();
        }
        final owners = <SemanticsData>[];
        final visible = <String>[];
        void visit(SemanticsNode node, [bool hidden = false]) {
          final data = node.getSemanticsData();
          if (data.scrollPosition != null) {
            owners.add(data);
          }
          final invisible = hidden || data.hasFlag(SemanticsFlag.isHidden);
          if (!invisible && data.label.startsWith('row ')) {
            visible.add(data.label);
          }
          node.visitChildren((child) {
            visit(child, invisible);
            return true;
          });
        }

        visit(tester.getSemantics(find.byType(Scrollable)));
        final owner = owners.single;
        expect(owner.scrollPosition, index * 100);
        expect(owner.scrollChildCount, isNull);
        expect(owner.scrollIndex, expected);
        expect(visible, ['row $index']);
      }
    } finally {
      handle.dispose();
    }
  });

  testWidgets('Sliver delegates do not restore skipped indexes', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      Widget row(int index) => Semantics(
        container: true,
        label: 'row $index',
        child: const SizedBox(height: 20),
      );

      Widget explicitRow(int index) => index == 2
          ? IndexedSemantics(index: 42, child: row(index))
          : row(index);

      Future<Map<String, int?>> indexesForView(Widget view) async {
        await tester.pumpWidget(
          Directionality(textDirection: TextDirection.ltr, child: view),
        );
        final named = <String, int?>{};
        void visit(SemanticsNode node, [int? parentIndex]) {
          final rowIndex = node.indexInParent ?? parentIndex;
          final label = node.getSemanticsData().label;
          if (label.startsWith('row ')) {
            named[label] = rowIndex;
          }
          node.visitChildren((child) {
            visit(child, rowIndex);
            return true;
          });
        }

        visit(tester.getSemantics(find.byType(Scrollable)));
        return named;
      }

      Future<Map<String, int?>> indexes(
        SliverChildDelegate delegate, {
        bool paddedList = false,
      }) => indexesForView(
        paddedList
            ? MediaQuery(
                data: const MediaQueryData(padding: EdgeInsets.all(12)),
                child: ListView.custom(
                  itemExtent: 20,
                  childrenDelegate: delegate,
                ),
              )
            : CustomScrollView(slivers: [SliverList(delegate: delegate)]),
      );

      SliverChildDelegate alternating() => SliverChildBuilderDelegate(
        (_, index) => row(index),
        childCount: 3,
        semanticIndexCallback: (_, index) => index.isEven ? index ~/ 2 : null,
      );
      expect(await indexes(alternating()), {
        'row 0': 0,
        'row 1': null,
        'row 2': 1,
      });
      expect(await indexes(alternating(), paddedList: true), {
        'row 0': 0,
        'row 1': null,
        'row 2': 1,
      });
      const explicitOnly = {'row 0': null, 'row 1': null, 'row 2': 42};
      expect(
        await indexes(
          SliverChildBuilderDelegate(
            (_, index) => explicitRow(index),
            childCount: 3,
            addSemanticIndexes: false,
          ),
        ),
        explicitOnly,
      );
      for (final list in [
        ListView(
          addSemanticIndexes: false,
          children: List<Widget>.generate(3, explicitRow),
        ),
        ListView.builder(
          itemCount: 3,
          addSemanticIndexes: false,
          itemBuilder: (_, index) => explicitRow(index),
        ),
        ListView.separated(
          itemCount: 3,
          addSemanticIndexes: false,
          itemBuilder: (_, index) => explicitRow(index),
          separatorBuilder: (_, _) => const SizedBox(height: 1),
        ),
      ]) {
        expect(await indexesForView(list), explicitOnly);
      }
      const generated = {'row 0': 0, 'row 1': 1, 'row 2': 2};
      expect(
        await indexesForView(ListView(children: List<Widget>.generate(3, row))),
        generated,
      );
      expect(
        await indexesForView(
          ListView.separated(
            itemCount: 3,
            itemBuilder: (_, index) => row(index),
            separatorBuilder: (_, _) => const SizedBox(height: 1),
          ),
        ),
        generated,
      );
      expect(
        await indexes(
          SliverChildListDelegate(
            List<Widget>.generate(3, explicitRow),
            addSemanticIndexes: false,
          ),
        ),
        explicitOnly,
      );
    } finally {
      handle.dispose();
    }
  });
}
