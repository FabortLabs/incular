import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Tile extends StatefulWidget {
  const _Tile(this.index, {super.key});

  final int index;

  @override
  State<_Tile> createState() => _TileState();
}

class _TileState extends State<_Tile> with AutomaticKeepAliveClientMixin {
  int count = 0;

  @override
  bool get wantKeepAlive => true;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () => setState(() => count++),
      child: Text('tile ${widget.index}: $count'),
    );
  }
}

void main() {
  for (final parked in [false, true]) {
    testWidgets(
      'An explicit grid rekeys a cached tile without a callback: $parked',
      (tester) async {
        final controller = ScrollController();
        addTearDown(controller.dispose);
        Widget grid(bool swapped) => Directionality(
          textDirection: TextDirection.ltr,
          child: GridView(
            cacheExtent: 0,
            controller: controller,
            gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
              crossAxisCount: 4,
              mainAxisExtent: 55,
            ),
            children: List.generate(120, (slot) {
              final index = swapped && slot == 0
                  ? 5
                  : swapped && slot == 5
                  ? 0
                  : slot;
              if (index != 0 && index != 5) {
                return SizedBox(key: ValueKey<int>(index));
              }
              return _Tile(index, key: ValueKey<int>(index));
            }),
          ),
        );

        await tester.pumpWidget(grid(false));
        await tester.tap(find.text('tile 0: 0'));
        await tester.tap(find.text('tile 5: 0'));
        await tester.pump();
        final first = find.text('tile 0: 1');
        final second = find.text('tile 5: 1');
        final elements = [tester.element(first), tester.element(second)];
        final offsets = [tester.getTopLeft(first), tester.getTopLeft(second)];
        if (parked) {
          controller.jumpTo(1000);
          await tester.pump();
        }
        await tester.pumpWidget(grid(true));
        if (parked) {
          expect(first, findsNothing);
          expect(second, findsNothing);
          controller.jumpTo(0);
          await tester.pump();
        }
        expect(tester.element(first), same(elements[0]));
        expect(tester.element(second), same(elements[1]));
        expect(tester.getTopLeft(first), offsets[1]);
        expect(tester.getTopLeft(second), offsets[0]);
      },
    );
  }

  testWidgets('A keyed move replaces an occupied slot while columns change', (
    tester,
  ) async {
    Widget grid(bool after) => Directionality(
      textDirection: TextDirection.ltr,
      child: GridView.count(
        crossAxisCount: after ? 2 : 4,
        children: List.generate(40, (index) {
          if ((!after && index == 5) || (after && index == 0)) {
            return const _Tile(5, key: ValueKey<int>(5));
          }
          if (!after && index == 0) {
            return const SizedBox(child: Text('old occupant'));
          }
          if (after && index == 5) {
            return const Text('replacement tile');
          }
          return const SizedBox();
        }),
      ),
    );
    await tester.pumpWidget(grid(false));
    await tester.tap(find.text('tile 5: 0'));
    await tester.pump();
    final retained = find.text('tile 5: 1');
    final original = tester.element(retained);
    await tester.pumpWidget(grid(true));
    expect(tester.element(retained), same(original));
    expect(tester.getTopLeft(retained), Offset.zero);
    expect(find.text('old occupant', skipOffstage: false), findsNothing);
    expect(
      tester.getTopLeft(find.text('replacement tile', skipOffstage: false)),
      const Offset(400, 800),
    );
  });
}
