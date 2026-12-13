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
  testWidgets('Nested grid lanes preserve independently tapped tiles', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      for (final wrapper in ['none', 'decoration', 'opacity', 'semantics']) {
        Widget scene(int columns) {
          Widget lane(int start) {
            final grid = SliverGrid(
              delegate: SliverChildListDelegate(
                List<Widget>.generate(8, (i) => _CounterTile(index: start + i)),
              ),
              gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                crossAxisCount: columns,
                mainAxisExtent: 30,
              ),
            );
            return SliverCrossAxisExpanded(
              flex: 1,
              sliver: start != 100
                  ? grid
                  : switch (wrapper) {
                      'decoration' => DecoratedSliver(
                        decoration: const BoxDecoration(
                          color: Color(0xffffffff),
                        ),
                        sliver: grid,
                      ),
                      'opacity' => SliverOpacity(opacity: 0.5, sliver: grid),
                      'semantics' => SliverSemantics(
                        label: 'second lane',
                        container: true,
                        explicitChildNodes: true,
                        sliver: grid,
                      ),
                      _ => grid,
                    },
            );
          }

          return Directionality(
            textDirection: TextDirection.ltr,
            child: CustomScrollView(
              slivers: [
                SliverMainAxisGroup(
                  slivers: [
                    const SliverToBoxAdapter(child: SizedBox(height: 40)),
                    SliverCrossAxisGroup(slivers: [lane(0), lane(100)]),
                  ],
                ),
              ],
            ),
          );
        }

        await tester.pumpWidget(scene(4));
        await tester.tap(find.text('tile 5: 0'));
        await tester.pump();
        await tester.tap(find.text('tile 105: 0'));
        await tester.pump();
        await tester.tap(find.text('tile 105: 1'));
        await tester.pump();

        final first = find.text('tile 5: 1');
        final second = find.text('tile 105: 2');
        final firstElement = tester.element(first);
        final secondElement = tester.element(second);
        expect(tester.getTopLeft(first), const Offset(100, 70));
        expect(tester.getTopLeft(second), const Offset(500, 70));
        int? annotationId() {
          if (wrapper != 'semantics') return null;
          final annotation = tester.getSemantics(find.byType(SliverSemantics));
          expect(annotation.getSemanticsData().label, 'second lane');
          return annotation.id;
        }

        final before = annotationId();
        await tester.pumpWidget(scene(2));
        expect(annotationId(), before);
        expect(tester.element(first), same(firstElement));
        expect(tester.element(second), same(secondElement));
        expect(tester.getTopLeft(first), const Offset(200, 100));
        expect(tester.getTopLeft(second), const Offset(600, 100));
        await tester.pumpWidget(const SizedBox.shrink());
      }
    } finally {
      handle.dispose();
    }
  });
}
