import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a build consumes its own synchronous update without rebuilding',
    (tester) async {
      const measured = ValueKey<String>('measured');
      late StateSetter external;
      var width = 4.0;
      var builds = 0;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: StatefulBuilder(
              builder: (_, setState) {
                builds++;
                if (width == 4) {
                  setState(() => width = 8);
                }
                // The no-op entry exercises the same self-setState as the
                // framework BuildScope regression.
                setState(() {});
                external = setState;
                return SizedBox(key: measured, width: width, height: 10);
              },
            ),
          ),
        ),
      );
      expect(tester.getSize(find.byKey(measured)), const Size(8, 10));
      await tester.pump();
      expect(builds, 1);

      external(() => width = 12);
      await tester.pump();
      expect(tester.getSize(find.byKey(measured)), const Size(12, 10));
      await tester.pump();
      expect(builds, 2);
    },
  );
}
