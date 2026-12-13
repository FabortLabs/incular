import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'table row aligns real cell baselines and uses the common baseline for cells without a baseline',
    (tester) async {
      final GlobalKey first = GlobalKey();
      final GlobalKey second = GlobalKey();
      final GlobalKey plain = GlobalKey();
      final GlobalKey below = GlobalKey();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: Baseline(
              baseline: 40,
              baselineType: TextBaseline.alphabetic,
              child: Table(
                defaultColumnWidth: const FixedColumnWidth(40),
                defaultVerticalAlignment: TableCellVerticalAlignment.baseline,
                textBaseline: TextBaseline.alphabetic,
                children: [
                  TableRow(
                    children: [
                      Baseline(
                        key: first,
                        baseline: 12,
                        baselineType: TextBaseline.alphabetic,
                        child: const Text('a', style: TextStyle(fontSize: 20)),
                      ),
                      Baseline(
                        key: second,
                        baseline: 20,
                        baselineType: TextBaseline.alphabetic,
                        child: const Text('b', style: TextStyle(fontSize: 14)),
                      ),
                      SizedBox(key: plain, height: 18),
                    ],
                  ),
                  TableRow(
                    children: [
                      SizedBox(key: below, height: 12),
                      const SizedBox.shrink(),
                      const SizedBox.shrink(),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      final finder = find.byType(Table);
      final Offset origin = tester.getTopLeft(finder);
      // The Baseline parent asks the real Table for its baseline during
      // layout: a target of 40 puts the table with baseline 20 at y=20.
      expect(origin, const Offset(0, 20));
      expect(tester.getTopLeft(find.byKey(first)) - origin, const Offset(0, 8));
      expect(tester.getTopLeft(find.byKey(second)) - origin, const Offset(40, 0));
      expect(tester.getTopLeft(find.byKey(plain)) - origin, const Offset(80, 20));
      expect(tester.getTopLeft(find.byKey(below)) - origin, const Offset(0, 25));
      final RenderTable table = tester.renderObject(finder);
      expect(table.size, const Size(120, 37));
    },
  );
}
