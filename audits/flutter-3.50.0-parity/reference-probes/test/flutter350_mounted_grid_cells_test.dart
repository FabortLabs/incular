import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const keys = [ValueKey(0), ValueKey(1), ValueKey(2), ValueKey(3)];
const tiles = [
  SizedBox(key: ValueKey(0)),
  SizedBox(key: ValueKey(1)),
  SizedBox(key: ValueKey(2)),
  SizedBox(key: ValueKey(3)),
  SizedBox(key: ValueKey(4)),
];

Widget host(Widget child, {double height = 200}) => Directionality(
  textDirection: TextDirection.ltr,
  child: Align(
    alignment: Alignment.topLeft,
    child: SizedBox(width: 200, height: height, child: child),
  ),
);

List<Offset> origins(WidgetTester tester) =>
    keys.map((key) => tester.getTopLeft(find.byKey(key))).toList();

void main() {
  testWidgets('GridView measures the actual cells in both axes and reverse', (
    tester,
  ) async {
    await tester.pumpWidget(
      host(GridView.count(crossAxisCount: 2, children: tiles.take(4).toList())),
    );
    expect(origins(tester), const [
      Offset(0, 0),
      Offset(100, 0),
      Offset(0, 100),
      Offset(100, 100),
    ]);
    for (final key in keys) {
      expect(tester.getSize(find.byKey(key)), const Size(100, 100));
    }

    await tester.pumpWidget(
      host(
        GridView.count(
          crossAxisCount: 2,
          scrollDirection: Axis.horizontal,
          children: tiles.take(4).toList(),
        ),
      ),
    );
    expect(origins(tester), const [
      Offset(0, 0),
      Offset(0, 100),
      Offset(100, 0),
      Offset(100, 100),
    ]);

    await tester.pumpWidget(
      host(GridView.count(crossAxisCount: 2, reverse: true, children: tiles)),
    );
    expect(tester.getTopLeft(find.byKey(keys.first)), const Offset(0, 100));

    await tester.pumpWidget(
      host(
        GridView.count(
          crossAxisCount: 2,
          padding: const EdgeInsets.all(10),
          children: tiles.take(4).toList(),
        ),
      ),
    );
    expect(tester.getTopLeft(find.byKey(keys.first)), const Offset(10, 10));
  });

  testWidgets('AnimatedGrid retained tiles reflow under a changed delegate', (
    tester,
  ) async {
    Widget scene(int count) => host(
      AnimatedGrid(
        gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
          crossAxisCount: count,
        ),
        initialItemCount: 4,
        itemBuilder: (_, index, _) => tiles[index],
      ),
    );
    await tester.pumpWidget(scene(2));
    expect(origins(tester), const [
      Offset(0, 0),
      Offset(100, 0),
      Offset(0, 100),
      Offset(100, 100),
    ]);
    final second = tester.element(find.byKey(keys[1]));
    await tester.pumpWidget(scene(3));
    expect(tester.getTopLeft(find.byKey(keys[1])).dx, closeTo(200 / 3, 0.001));
    expect(tester.element(find.byKey(keys[1])), same(second));
  });
}
