import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final bool parked in <bool>[false, true]) {
    testWidgets('keyed grid tiles move between rows while parked=$parked', (
      WidgetTester tester,
    ) async {
      final ScrollController controller = ScrollController();
      int nextStamp = 0;
      Widget grid(bool swapped) {
        int destination(int index) {
          if (!swapped) return index;
          return switch (index) {
            0 => 5,
            5 => 0,
            _ => index,
          };
        }

        return Directionality(
          textDirection: TextDirection.ltr,
          child: GridView.builder(
            controller: controller,
            cacheExtent: 0,
            itemCount: 60,
            gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
              crossAxisCount: 4,
            ),
            findChildIndexCallback: (Key key) =>
                destination((key as ValueKey<int>).value),
            itemBuilder: (BuildContext context, int index) {
              final int id = destination(index);
              return id == 0 || id == 5
                  ? _Tile(key: ValueKey<int>(id), stamp: () => nextStamp++)
                  : SizedBox(key: ValueKey<int>(id));
            },
          ),
        );
      }

      await tester.pumpWidget(grid(false));
      final List<Finder> tiles = <Finder>[
        find.byKey(const ValueKey<int>(0)),
        find.byKey(const ValueKey<int>(5)),
      ];
      final List<_TileState> states = tiles
          .map(tester.state<_TileState>)
          .toList();
      final List<int> stamps = states
          .map((_TileState state) => state.stamp)
          .toList();
      final List<Offset> origins = tiles.map(tester.getTopLeft).toList();
      if (parked) {
        controller.jumpTo(1400);
        await tester.pump();
      }
      await tester.pumpWidget(grid(true));
      if (parked) {
        controller.jumpTo(0);
        await tester.pump();
      }
      for (int i = 0; i < tiles.length; i++) {
        final _TileState state = tester.state<_TileState>(tiles[i]);
        expect(identical(state, states[i]), isTrue);
        expect(state.stamp, stamps[i]);
        expect(tester.getTopLeft(tiles[i]), origins[1 - i]);
      }
      expect(nextStamp, 2);
      await tester.pumpWidget(const SizedBox());
      controller.dispose();
    });
  }
}

class _Tile extends StatefulWidget {
  const _Tile({super.key, required this.stamp});

  final int Function() stamp;

  @override
  State<_Tile> createState() => _TileState();
}

class _TileState extends State<_Tile>
    with AutomaticKeepAliveClientMixin<_Tile> {
  late final int stamp = widget.stamp();

  @override
  bool get wantKeepAlive => true;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return Semantics(label: 'state $stamp', child: const SizedBox.expand());
  }
}
