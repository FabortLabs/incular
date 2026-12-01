import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

List<double> measure(RenderBox box) => [
  box.getMinIntrinsicWidth(double.infinity),
  box.getMaxIntrinsicWidth(double.infinity),
  box.getMinIntrinsicHeight(double.infinity),
  box.getMaxIntrinsicHeight(double.infinity),
];

Widget root(Widget child) => Directionality(
  textDirection: TextDirection.ltr,
  child: Center(child: child),
);

Widget stack({required bool positioned}) => Stack(
  children: [
    const SizedBox(width: 45, height: 80),
    const SizedBox(width: 65, height: 27),
    Positioned(
      left: positioned ? 11 : null,
      top: positioned ? 8 : null,
      child: const SizedBox(width: 300, height: 240),
    ),
  ],
);

void main() {
  testWidgets(
    'stack takes maxima of non-positioned children and tracks parent data',
    (tester) async {
      await tester.pumpWidget(root(stack(positioned: true)));
      final box = tester.renderObject<RenderBox>(find.byType(Stack));
      expect(measure(box), [65, 65, 80, 80]);
      await tester.pumpWidget(root(stack(positioned: false)));
      expect(
        identical(tester.renderObject<RenderBox>(find.byType(Stack)), box),
        isTrue,
      );
      expect(measure(box), [300, 300, 240, 240]);
      await tester.pumpWidget(root(stack(positioned: true)));
      expect(measure(box), [65, 65, 80, 80]);
    },
  );

  testWidgets(
    'inactive IndexedStack children contribute to intrinsic dimensions',
    (tester) async {
      await tester.pumpWidget(
        root(
          const IndexedStack(
            index: 0,
            children: [
              SizedBox(width: 25, height: 50),
              SizedBox(width: 65, height: 19),
            ],
          ),
        ),
      );
      expect(
        measure(tester.renderObject<RenderBox>(find.byType(IndexedStack))),
        [65, 65, 50, 50],
      );
    },
  );

  testWidgets('Placeholder uses its supplied child for intrinsic dimensions', (
    tester,
  ) async {
    await tester.pumpWidget(
      root(const Placeholder(child: SizedBox(width: 37, height: 23))),
    );
    expect(measure(tester.renderObject<RenderBox>(find.byType(Placeholder))), [
      37,
      37,
      23,
      23,
    ]);
  });

  testWidgets('IntrinsicWidth uses the real Stack result in layout', (
    tester,
  ) async {
    await tester.pumpWidget(
      root(IntrinsicWidth(child: stack(positioned: true))),
    );
    expect(tester.getSize(find.byType(IntrinsicWidth)), const Size(65, 80));
  });

  testWidgets(
    'mounted positioned data passes through a builder without rebuilding',
    (tester) async {
      var builds = 0;
      await tester.pumpWidget(
        root(
          Stack(
            children: [
              const SizedBox(width: 30, height: 40),
              Builder(
                builder: (context) {
                  builds++;
                  return const Positioned(
                    left: 3,
                    child: SizedBox(width: 200, height: 300),
                  );
                },
              ),
            ],
          ),
        ),
      );
      final previous = builds;
      expect(previous, greaterThan(0));
      expect(measure(tester.renderObject<RenderBox>(find.byType(Stack))), [
        30,
        30,
        40,
        40,
      ]);
      expect(builds, previous);
    },
  );
}
