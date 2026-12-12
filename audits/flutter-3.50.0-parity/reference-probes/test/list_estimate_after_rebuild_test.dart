import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

typedef RowSpec = (int, double);

List<RowSpec> baseline() => List.generate(40, (i) => (i, 30.0 + 4.0 * i));

Widget scene(
  ScrollController controller,
  List<RowSpec> rows, {
  bool seeded = false,
  double height = 100,
}) => Directionality(
  textDirection: TextDirection.ltr,
  child: Align(
    alignment: Alignment.topLeft,
    child: SizedBox(
      width: 100,
      height: height,
      child: ListView.builder(
        controller: controller,
        itemCount: rows.length,
        itemExtentBuilder: seeded ? (i, dimensions) => rows[i].$2 : null,
        itemBuilder: (context, i) {
          final (key, extent) = rows[i];
          return SizedBox(
            key: ValueKey<int>(key),
            height: extent,
            width: 100,
            child: Semantics(label: 'row$key', child: const SizedBox.expand()),
          );
        },
      ),
    ),
  ),
);

void checkWindow(
  WidgetTester tester,
  ScrollController controller,
  List<RowSpec> rows, {
  required double pixels,
  required double maximum,
  required List<int> materialized,
  required List<double> origins,
}) {
  final present = <int>[];
  final paint = <double>[];
  for (final (key, _) in rows) {
    final found = find.byKey(ValueKey<int>(key), skipOffstage: false);
    if (found.evaluate().isEmpty) {
      continue;
    }
    present.add(key);
    final bounds = tester.getRect(found);
    if (bounds.top < 100 && bounds.bottom > 0) {
      paint.add(bounds.top);
    }
  }
  expect(controller.offset, pixels);
  expect(controller.position.maxScrollExtent, closeTo(maximum, 0.00001));
  expect(present, materialized);
  expect(paint, origins);
}

void main() {
  final swaps = baseline();
  final first = swaps[0];
  swaps[0] = swaps[8];
  swaps[8] = first;
  final edits = <String, List<RowSpec>>{
    'same': baseline(),
    'insert': [(100, 50), ...baseline()],
    'remove': baseline().skip(1).toList(),
    'swap': swaps,
    'replace': List.generate(40, (i) => (50 + i, 44)),
  };
  const expected = <String, (double, int, List<double>)>{
    'same': (1900, 11, [-6, 40, 90]),
    'insert': (1875.4545454545455, 11, [-36, 2, 44, 90]),
    'remove': (1928, 10, [-36, 10, 60]),
    'swap': (1900, 11, [-16, 26, 72]),
    'replace': (1660, 12, [-18, 26, 70]),
  };
  for (final seeded in [false, true]) {
    for (final MapEntry(key: name, value: rows) in edits.entries) {
      testWidgets('sample after $name, seeded=$seeded', (tester) async {
        final controller = ScrollController();
        addTearDown(controller.dispose);
        await tester.pumpWidget(scene(controller, baseline(), seeded: seeded));
        controller.jumpTo(150);
        await tester.pump();
        checkWindow(
          tester,
          controller,
          baseline(),
          pixels: 150,
          maximum: 1900,
          materialized: List.generate(11, (i) => i),
          origins: [-6, 40, 90],
        );
        await tester.pumpWidget(scene(controller, rows, seeded: seeded));
        final (max, count, paint) = expected[name]!;
        checkWindow(
          tester,
          controller,
          rows,
          pixels: 150,
          maximum: max,
          materialized: rows.take(count).map((row) => row.$1).toList(),
          origins: paint,
        );
      });
    }

    testWidgets('offscreen prefix changes, seeded=$seeded', (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      final old = List<RowSpec>.generate(100, (i) => (i, i < 10 ? 80 : 48));
      final updated = List<RowSpec>.generate(
        100,
        (i) => (1000 + i, i < 10 ? 20 : 48),
      );
      await tester.pumpWidget(scene(controller, old, height: 800));
      await tester.pumpWidget(scene(controller, old));
      controller.jumpTo(4000);
      await tester.pump();
      checkWindow(
        tester,
        controller,
        old,
        pixels: 4000,
        maximum: 5020,
        materialized: List.generate(13, (i) => 71 + i),
        origins: [-32, 16, 64],
      );

      await tester.pumpWidget(scene(controller, updated, seeded: seeded));
      checkWindow(
        tester,
        controller,
        updated,
        pixels: 4000,
        maximum: seeded ? 4420 : 5020,
        materialized: List.generate(
          seeded ? 14 : 13,
          (i) => (seeded ? 1083 : 1071) + i,
        ),
        origins: seeded ? [-8, 40, 88] : [-32, 16, 64],
      );
      controller.jumpTo(0);
      await tester.pump();
      checkWindow(
        tester,
        controller,
        updated,
        pixels: 0,
        maximum: 2700,
        materialized: List.generate(14, (i) => 1000 + i),
        origins: [0, 20, 40, 60, 80],
      );
    });
  }
}
