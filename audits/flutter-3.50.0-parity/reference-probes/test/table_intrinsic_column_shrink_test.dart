import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('table shrinks max-content text only to its minimum intrinsic width', (tester) async {
    final GlobalKey first = GlobalKey();
    final GlobalKey second = GlobalKey();
    for (final (double width, double a, double b, double height) in const [
      (180.0, 133.0, 47.0, 14.0),
      (120.0, 80.0, 40.0, 28.0),
      (96.0, 56.0, 40.0, 28.0),
      (80.0, 56.0, 40.0, 28.0),
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: width,
              child: Table(
                defaultColumnWidth: const IntrinsicColumnWidth(),
                columnWidths: const {1: FixedColumnWidth(40)},
                children: [
                  TableRow(
                    children: [
                      Text('AAAA AAAA', key: first, style: const TextStyle(fontSize: 14)),
                      SizedBox(key: second, height: 10),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      expect(
        tester.getSize(find.byKey(first)),
        Size(a, height),
        reason: 'text at table width $width',
      );
      expect(tester.getSize(find.byKey(second)), Size(b, 10));
      expect(tester.getTopLeft(find.byKey(second)).dx, a);
      final RenderTable table = tester.renderObject(find.byType(Table));
      expect(table.size, Size(width, height));
      for (final bound in [100.0, double.infinity]) {
        expect(table.getMinIntrinsicWidth(bound), 96.0);
        expect(table.getMaxIntrinsicWidth(bound), 166.0);
      }
      expect(table.getMinIntrinsicHeight(width), height);
      expect(table.getMaxIntrinsicHeight(width), height);
    }
  });
}
