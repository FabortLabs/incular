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

int _swap(int index, bool swapped) => switch ((index, swapped)) {
  (0, true) => 5,
  (5, true) => 0,
  _ => index,
};

void main() {
  for (final (remap, parked) in [
    (true, false),
    (false, false),
    (true, true),
    (false, true),
  ]) {
    testWidgets(
      'A newly enabled index lookup controls a keyed move: $remap, $parked',
      (tester) async {
        final controller = ScrollController();
        addTearDown(controller.dispose);
        var lookupCalls = 0;
        Widget grid(bool swapped) => Directionality(
          textDirection: TextDirection.ltr,
          child: GridView.builder(
            controller: controller,
            cacheExtent: 0,
            gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
              crossAxisCount: 4,
              mainAxisExtent: 55,
            ),
            itemCount: 120,
            findChildIndexCallback: swapped
                ? (key) {
                    final index = (key as ValueKey<int>).value;
                    if (index == 5) lookupCalls++;
                    return remap ? _swap(index, true) : null;
                  }
                : null,
            itemBuilder: (_, slot) {
              final index = _swap(slot, swapped);
              return _Tile(index, key: ValueKey<int>(index));
            },
          ),
        );
        await tester.pumpWidget(grid(false));
        await tester.tap(find.text('tile 5: 0'));
        await tester.pump();
        final selected = find.text('tile 5: 1');
        final element = tester.element(selected);
        if (parked) {
          controller.jumpTo(1000);
          await tester.pump();
        }
        await tester.pumpWidget(grid(true));
        if (parked) {
          expect(selected, findsNothing);
          controller.jumpTo(0);
          await tester.pump();
        }
        expect(lookupCalls, 1);
        if (remap) {
          expect(tester.element(selected), same(element));
          expect(tester.getTopLeft(selected), Offset.zero);
        } else {
          expect(selected, findsNothing);
          final replacement = find.text('tile 5: 0');
          expect(tester.element(replacement), isNot(same(element)));
          expect(tester.getTopLeft(replacement), Offset.zero);
        }
      },
    );
  }
}
