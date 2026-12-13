import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('RenderSliverConstrainedCrossAxis rejects negative and NaN limits', () {
    for (final extent in <double>[-1, double.nan, double.negativeInfinity]) {
      expect(
        () => RenderSliverConstrainedCrossAxis(maxExtent: extent),
        throwsAssertionError,
      );
    }
  });

  testWidgets('zero and infinite width limits resolve against the viewport', (
    WidgetTester tester,
  ) async {
    for (final (limit, width) in <(double, double)>[
      (0, 0),
      (125, 125),
      (double.infinity, 800),
    ]) {
      const key = ValueKey<String>('lane child');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            slivers: <Widget>[
              SliverConstrainedCrossAxis(
                maxExtent: limit,
                sliver: const SliverToBoxAdapter(
                  child: SizedBox(key: key, height: 18),
                ),
              ),
            ],
          ),
        ),
      );
      expect(tester.takeException(), isNull);
      expect(tester.getSize(find.byKey(key)), Size(width, 18));
    }
  });
}
