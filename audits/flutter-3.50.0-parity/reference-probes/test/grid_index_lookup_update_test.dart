import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _CounterTile extends StatefulWidget {
  const _CounterTile({super.key});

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
      child: Text('tile 5: $count'),
    );
  }
}

void main() {
  for (final initialLookup in [false, true]) {
    testWidgets(
      'Updating the grid index lookup retains the tile: $initialLookup',
      (tester) async {
        Widget scene(bool lookup, int columns) => Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            slivers: [
              SliverGrid(
                delegate: SliverChildBuilderDelegate(
                  (_, index) => index == 5
                      ? const _CounterTile(key: ValueKey<int>(5))
                      : SizedBox(key: ValueKey<int>(index)),
                  childCount: 12,
                  findChildIndexCallback: lookup
                      ? (key) => (key as ValueKey<int>).value
                      : null,
                ),
                gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                  crossAxisCount: columns,
                  mainAxisExtent: 55,
                ),
              ),
            ],
          ),
        );
        await tester.pumpWidget(scene(initialLookup, 4));
        await tester.tap(find.text('tile 5: 0'));
        await tester.pump();
        final selected = find.text('tile 5: 1');
        final original = tester.element(selected);
        expect(tester.getTopLeft(selected), const Offset(200, 55));

        await tester.pumpWidget(scene(!initialLookup, 2));
        expect(tester.element(selected), same(original));
        expect(tester.getTopLeft(selected), const Offset(400, 110));

        await tester.pumpWidget(scene(initialLookup, 4));
        expect(tester.element(selected), same(original));
        expect(tester.getTopLeft(selected), const Offset(200, 55));
      },
    );
  }
}
