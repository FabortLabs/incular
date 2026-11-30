import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Row extends StatefulWidget {
  const _Row(this.label, this.allocate, {required super.key});

  final String label;
  final int Function() allocate;

  @override
  State<_Row> createState() => _RowState();
}

class _RowState extends State<_Row> {
  late final int retained = widget.allocate();

  @override
  Widget build(BuildContext context) =>
      SizedBox(height: 50, child: Text('${widget.label}: $retained'));
}

void main() {
  testWidgets('separated slivers move keyed state but not semantic slots', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    var allocated = 0;
    Widget scene(List<String> order) => Directionality(
      textDirection: TextDirection.ltr,
      child: CustomScrollView(
        semanticChildCount: order.length,
        slivers: [
          SliverList.separated(
            itemCount: order.length,
            itemBuilder: (context, index) => _Row(
              order[index],
              () => ++allocated,
              key: ValueKey<String>(order[index]),
            ),
            separatorBuilder: (context, index) =>
                SizedBox(height: 10, child: Text('separator $index')),
            findItemIndexCallback: (key) =>
                order.indexOf((key as ValueKey<String>).value),
          ),
        ],
      ),
    );
    try {
      for (final (order, labels) in [
        (['A', 'B', 'C'], ['A: 1', 'B: 2', 'C: 3']),
        (['C', 'B', 'A'], ['C: 3', 'B: 2', 'A: 1']),
      ]) {
        await tester.pumpWidget(scene(order));
        expect(allocated, 3);
        for (final (index, label) in labels.indexed) {
          final row = find.text(label);
          expect(tester.getTopLeft(row).dy, 60 * index);
          final ancestor = find.ancestor(
            of: row,
            matching: find.byType(IndexedSemantics),
          );
          expect(tester.widget<IndexedSemantics>(ancestor).index, index);
        }
        for (var index = 0; index < 2; index++) {
          final label = 'separator $index';
          expect(find.bySemanticsLabel(label), findsOneWidget);
          expect(
            find.ancestor(
              of: find.text(label),
              matching: find.byType(IndexedSemantics),
            ),
            findsNothing,
          );
        }
      }
    } finally {
      handle.dispose();
    }
  });
}
