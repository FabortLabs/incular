import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('row decorations move behind their cells and retire without stale paint', (
    tester,
  ) async {
    const Color red = Color(0xffff0000);
    const Color blue = Color(0xff0000ff);
    const Color green = Color(0xff00ff00);
    final GlobalKey tableKey = GlobalKey();
    Future<void> mount({required bool moved, required bool redVisible}) async {
      final TableRow a = TableRow(
        key: const ValueKey(1),
        decoration: redVisible ? const BoxDecoration(color: red) : null,
        children: const [
          ColoredBox(color: green, child: SizedBox(height: 20)),
          SizedBox(height: 20),
        ],
      );
      const TableRow b = TableRow(
        key: ValueKey(2),
        decoration: BoxDecoration(color: blue),
        children: [SizedBox(height: 25), SizedBox(height: 25)],
      );
      final Widget table = Table(
        key: tableKey,
        defaultColumnWidth: const FixedColumnWidth(40),
        children: moved ? [b, a] : [a, b],
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: moved
                ? Padding(padding: const EdgeInsets.only(left: 10, top: 20), child: table)
                : table,
          ),
        ),
      );
      expect(tester.takeException(), isNull);
    }

    await mount(moved: false, redVisible: true);
    final RenderTable table = tester.renderObject(find.byKey(tableKey));
    expect(
      table,
      paints
        ..rect(rect: const Rect.fromLTWH(0, 0, 80, 20), color: red)
        ..rect(rect: const Rect.fromLTWH(0, 20, 80, 25), color: blue)
        ..rect(rect: const Rect.fromLTWH(0, 0, 40, 20), color: green),
    );

    await mount(moved: true, redVisible: true);
    expect(tester.renderObject(find.byKey(tableKey)), same(table));
    expect(
      table,
      paints
        ..rect(rect: const Rect.fromLTWH(0, 0, 80, 25), color: blue)
        ..rect(rect: const Rect.fromLTWH(0, 25, 80, 20), color: red)
        ..rect(rect: const Rect.fromLTWH(0, 25, 40, 20), color: green),
    );

    await mount(moved: true, redVisible: false);
    expect(table, isNot(paints..rect(color: red)));
    expect(table, paints..rect(rect: const Rect.fromLTWH(0, 0, 80, 25), color: blue));
  });
}
