// Numeric counterpart to the original diagnostic tree's nine intrinsic cells.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Intrinsic table diagnostics refer to the actual row-major cells',
    (WidgetTester tester) async {
      const labels = ['A', 'B', 'C', 'D', 'EEE', 'F', 'G', 'H', 'III'];
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Table(
            defaultColumnWidth: const IntrinsicColumnWidth(),
            children: [
              for (var row = 0; row < 3; row++)
                TableRow(
                  children: [
                    for (var column = 0; column < 3; column++)
                      Text(labels[row * 3 + column]),
                  ],
                ),
            ],
          ),
        ),
      );
      const x = [0.0, 248.0, 524.0];
      const width = [248.0, 276.0, 276.0];
      for (var index = 0; index < labels.length; index++) {
        final column = index % 3, row = index ~/ 3;
        expect(
          tester.getRect(find.text(labels[index])),
          Rect.fromLTWH(x[column], row * 14.0, width[column], 14.0),
        );
      }
    },
  );
}
