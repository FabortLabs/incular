import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('wheel row matrices project the centered child plane', (
    WidgetTester tester,
  ) async {
    final FixedExtentScrollController controller = FixedExtentScrollController(
      initialItem: 10,
    );
    addTearDown(controller.dispose);
    final List<int> tapped = <int>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListWheelScrollView(
          controller: controller,
          itemExtent: 100,
          offAxisFraction: 0.15,
          children: <Widget>[
            for (int index = 0; index < 100; index++)
              GestureDetector(
                key: ValueKey<int>(index),
                onTap: () => tapped.add(index),
                child: const ColoredBox(
                  color: Color(0xFFFFFFFF),
                  child: SizedBox(width: 100, height: 100),
                ),
              ),
          ],
        ),
      ),
    );
    final RenderListWheelViewport viewport = tester.allRenderObjects
        .whereType<RenderListWheelViewport>()
        .single;
    final List<List<double>> actual = <List<double>>[];
    for (final int row in <int>[7, 8, 9, 10, 11, 12, 13]) {
      final RenderBox box = tester.renderObject<RenderBox>(
        find.byKey(ValueKey<int>(row)),
      );
      final Matrix4 matrix = box.getTransformTo(viewport);
      final Offset leading = MatrixUtils.transformPoint(matrix, Offset.zero);
      final Offset center = MatrixUtils.transformPoint(
        matrix,
        const Offset(50, 50),
      );
      final Offset trailing = MatrixUtils.transformPoint(
        matrix,
        const Offset(100, 100),
      );
      actual.add(<double>[
        leading.dx,
        leading.dy,
        center.dx,
        center.dy,
        trailing.dx,
        trailing.dy,
      ]);
    }
    // Record viewport-local positions measured on real render children.
    const List<List<double>> expected = <List<double>>[
      <double>[333.18525, 39.16335, 376.68419, 58.28952, 425.77831, 79.87584],
      <double>[340.35230, 82.56210, 388.24919, 114.88297, 440.79447, 150.34059],
      <double>[
        346.45191,
        154.34757,
        396.80582,
        198.58441,
        449.77949,
        245.12276,
      ],
      <double>[350, 250, 400, 300, 450, 350],
      <double>[
        349.90920,
        354.87724,
        396.80582,
        401.41559,
        441.38322,
        445.65243,
      ],
      <double>[
        346.20949,
        449.65941,
        388.24919,
        485.11703,
        426.56988,
        517.43790,
      ],
      <double>[
        340.02636,
        520.12416,
        376.68419,
        541.71048,
        409.16419,
        560.83665,
      ],
    ];
    expect(actual, hasLength(expected.length));
    for (int row = 0; row < expected.length; row++) {
      for (int component = 0; component < expected[row].length; component++) {
        expect(
          actual[row][component],
          closeTo(expected[row][component], 0.00005),
        );
      }
    }
    for (final List<double> sample in expected) {
      await tester.tapAt(viewport.localToGlobal(Offset(sample[2], sample[3])));
    }
    expect(tapped, <int>[7, 8, 9, 10, 11, 12, 13]);
  });
}
