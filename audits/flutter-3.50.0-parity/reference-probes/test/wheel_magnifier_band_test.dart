import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('partially overlapping rows split at the magnifier band', (
    WidgetTester tester,
  ) async {
    final ScrollController controller = ScrollController(
      initialScrollOffset: 106,
    );
    addTearDown(controller.dispose);
    final GlobalKey boundary = GlobalKey();
    final List<int> taps = <int>[];
    const List<Color> colors = <Color>[
      Color(0xFFFF0000),
      Color(0xFF00FF00),
      Color(0xFF0000FF),
      Color(0xFFFFFF00),
      Color(0xFFFF00FF),
      Color(0xFF00FFFF),
    ];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox.square(
            dimension: 400,
            child: RepaintBoundary(
              key: boundary,
              child: ListWheelScrollView(
                controller: controller,
                itemExtent: 60,
                useMagnifier: true,
                magnification: 1.5,
                overAndUnderCenterOpacity: 0.5,
                children: <Widget>[
                  for (int i = 0; i < colors.length; i++)
                    GestureDetector(
                      onTap: () => taps.add(i),
                      child: SizedBox(
                        width: 100,
                        child: ColoredBox(color: colors[i]),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    expect(tester.layers.whereType<OpacityLayer>().single.alpha, 128);
    final RenderRepaintBoundary render = tester.renderObject(
      find.byKey(boundary),
    );
    final ByteData data = (await tester.runAsync(() async {
      final ui.Image image = await render.toImage();
      try {
        return (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
      } finally {
        image.dispose();
      }
    }))!;
    List<int> pixel(int x, int y) {
      final int index = (y * 400 + x) * 4;
      return List<int>.generate(
        4,
        (int channel) => data.getUint8(index + channel),
      );
    }

    expect(pixel(200, 150), <int>[0, 255, 0, 128]);
    expect(pixel(200, 154), <int>[0, 255, 0, 128]);
    expect(pixel(200, 155), <int>[0, 255, 0, 255]);
    expect(pixel(200, 158), <int>[0, 255, 0, 255]);
    expect(pixel(127, 158), <int>[0, 255, 0, 255]);
    expect(pixel(200, 185), <int>[0, 0, 255, 255]);
    expect(pixel(200, 244), <int>[0, 0, 255, 255]);
    expect(pixel(200, 248), <int>[255, 255, 0, 128]);
    expect(pixel(127, 185), <int>[0, 0, 255, 255]);
    expect(pixel(124, 185), <int>[0, 0, 0, 0]);

    await tester.tapAt(render.localToGlobal(const Offset(127, 158)));
    await tester.tapAt(render.localToGlobal(const Offset(127, 185)));
    expect(taps, isEmpty);
    await tester.tapAt(render.localToGlobal(const Offset(200, 158)));
    await tester.tapAt(render.localToGlobal(const Offset(200, 185)));
    expect(taps, <int>[1, 2]);
  });
}
