import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _CounterTile extends StatefulWidget {
  const _CounterTile({required this.index});

  final int index;

  @override
  State<_CounterTile> createState() => _CounterTileState();
}

class _CounterTileState extends State<_CounterTile> {
  int count = 0;

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () => setState(() => count++),
      child: Text('tile ${widget.index}: $count'),
    );
  }
}

void main() {
  testWidgets('A layout-built grid keeps its tile as viewport width changes', (
    tester,
  ) async {
    final widths = <double>[];
    final grid = SliverLayoutBuilder(
      builder: (_, constraints) {
        widths.add(constraints.crossAxisExtent);
        return SliverGrid(
          delegate: SliverChildListDelegate(
            List<Widget>.generate(8, (i) => _CounterTile(index: i)),
          ),
          gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
            crossAxisCount: constraints.crossAxisExtent > 400 ? 4 : 2,
            mainAxisExtent: 30,
          ),
        );
      },
    );
    Widget scene(double width) => Directionality(
      textDirection: TextDirection.ltr,
      child: Align(
        alignment: Alignment.topLeft,
        child: SizedBox(
          width: width,
          height: 600,
          child: CustomScrollView(slivers: [grid]),
        ),
      ),
    );

    await tester.pumpWidget(scene(800));
    await tester.tap(find.text('tile 5: 0'));
    await tester.pump();
    final selected = find.text('tile 5: 1');
    final element = tester.element(selected);
    expect(tester.getTopLeft(selected), const Offset(200, 30));
    await tester.pumpWidget(scene(400));
    expect(tester.element(selected), same(element));
    expect(tester.getTopLeft(selected), const Offset(200, 60));
    expect(widths, containsAllInOrder([800, 400]));
  });
}
