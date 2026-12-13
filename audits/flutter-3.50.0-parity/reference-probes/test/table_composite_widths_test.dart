import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('combined column widths use intrinsic floors and independently resolved flex', (
    tester,
  ) async {
    final GlobalKey first = GlobalKey();
    final GlobalKey second = GlobalKey();
    const TableColumnWidth flex = FlexColumnWidth();
    for (final (double width, TableColumnWidth policy, double a, double b) in const [
      (250.0, MaxColumnWidth(FixedColumnWidth(100), flex), 125.0, 125.0),
      (160.0, MaxColumnWidth(FixedColumnWidth(100), flex), 100.0, 60.0),
      (300.0, MinColumnWidth(FixedColumnWidth(100), flex), 150.0, 150.0),
      (300.0, MinColumnWidth(FlexColumnWidth(2), FlexColumnWidth(4)), 200.0, 100.0),
      (300.0, MaxColumnWidth(FlexColumnWidth(2), FlexColumnWidth(4)), 240.0, 60.0),
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: width,
              child: Table(
                columnWidths: {0: policy, 1: flex},
                children: [
                  TableRow(
                    children: [
                      SizedBox(key: first, height: 10),
                      SizedBox(key: second, height: 10),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      expect(tester.getSize(find.byKey(first)).width, closeTo(a, 0.0001), reason: '$width $policy');
      expect(
        tester.getSize(find.byKey(second)).width,
        closeTo(b, 0.0001),
        reason: '$width $policy',
      );
      expect(tester.getTopLeft(find.byKey(second)).dx, closeTo(a, 0.0001));
    }
  });
}
