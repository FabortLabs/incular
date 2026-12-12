import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('the retained container fills every pixel through a color tween', (
    tester,
  ) async {
    final frame = GlobalKey();
    final container = GlobalKey();
    const green = Color(0xff00ff00);
    const blue = Color(0xff0000ff);
    Future<void> mount(Color color) => tester.pumpWidget(
      RepaintBoundary(
        key: frame,
        child: AnimatedContainer(
          key: container,
          duration: const Duration(milliseconds: 200),
          decoration: BoxDecoration(color: color),
        ),
      ),
    );

    Future<void> filledExactly(Color color) async {
      final object =
          frame.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      await tester.runAsync(() async {
        final image = await object.toImage();
        try {
          expect((image.width, image.height), (800, 600));
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          final argb = color.toARGB32();
          final rgba = ((argb & 0xffffff) << 8) | (argb >> 24);
          for (var i = 0; i < 800 * 600; i++) {
            final actual = data.getUint32(i * 4);
            if (actual != rgba) {
              fail(
                'wrong fill at (${i % 800}, ${i ~/ 800}): ${actual.toRadixString(16)}',
              );
            }
          }
        } finally {
          image.dispose();
        }
      });
    }

    await mount(green);
    final render =
        container.currentContext!.findRenderObject()! as RenderDecoratedBox;
    expect(render.size, const Size(800, 600));
    await filledExactly(green);
    await mount(blue);
    expect(container.currentContext!.findRenderObject(), same(render));
    await filledExactly(green);

    await tester.pump(const Duration(milliseconds: 100));
    expect((render.decoration as BoxDecoration).color!.toARGB32(), 0xff008080);
    await filledExactly(const Color(0xff008080));
    await tester.pump(const Duration(milliseconds: 900));
    await filledExactly(blue);
    expect(container.currentContext!.findRenderObject(), same(render));
    expect(render.size, const Size(800, 600));
  });
}
