import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'PageView reports raw metrics while its controller keeps the centered page',
    (tester) async {
      for (final (fraction, offsets, expectedPages) in [
        (2.0, [90.0, 110.0, 90.0], [0.2, 0.3, 0.2]),
        (1.0, [49.0, 50.0, 49.0], [0.49, 0.5, 0.49]),
      ]) {
        final page = PageController(viewportFraction: fraction);
        addTearDown(page.dispose);
        final reports = <int>[];
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: SizedBox.square(
                dimension: 100,
                child: PageView(
                  key: ValueKey(fraction),
                  controller: page,
                  pageSnapping: false,
                  onPageChanged: reports.add,
                  children: List<Widget>.filled(5, const SizedBox.expand()),
                ),
              ),
            ),
          ),
        );
        expect(page.offset, fraction == 2 ? 50 : 0);
        expect(reports, isEmpty);
        const expectedReports = <List<int>>[
          [],
          [1],
          [1, 0],
        ];
        for (var i = 0; i < offsets.length; i++) {
          page.jumpTo(offsets[i]);
          await tester.pump();
          expect(page.page, closeTo(expectedPages[i], 0.0001));
          expect(reports, expectedReports[i]);
        }
      }
    },
  );
}
