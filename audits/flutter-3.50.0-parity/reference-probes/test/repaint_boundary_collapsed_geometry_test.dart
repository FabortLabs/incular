import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final mode in ['FittedBox', 'Transform', 'ScaleTransition']) {
    testWidgets(
      'RepaintBoundary hides dirty $mode content with no painted area',
      (tester) async {
        final key = GlobalKey();
        final animation = AnimationController(vsync: tester);
        addTearDown(animation.dispose);
        const red = ui.Color(0xffff0000);
        const blue = ui.Color(0xff0000ff);
        const green = ui.Color(0xff00ff00);
        ui.Color? oldColor;
        for (final (visible, color) in [
          (false, blue),
          (false, green),
          (true, green),
          (false, green),
          (false, blue),
          (true, blue),
        ]) {
          animation.value = visible ? 1 : 0;
          if (mode != 'ScaleTransition' || oldColor != color) {
            final leaf = SizedBox(
              width: mode != 'FittedBox' || visible ? 20 : 0,
              height: 20,
              child: ColoredBox(color: color),
            );
            await tester.pumpWidget(
              RepaintBoundary(
                key: key,
                child: Directionality(
                  textDirection: TextDirection.ltr,
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      const ColoredBox(color: red),
                      Center(
                        child: switch (mode) {
                          'FittedBox' => SizedBox.square(
                            dimension: 20,
                            child: FittedBox(child: leaf),
                          ),
                          'Transform' => Transform.scale(
                            scale: visible ? 1 : 0,
                            child: leaf,
                          ),
                          _ => ScaleTransition(scale: animation, child: leaf),
                        },
                      ),
                    ],
                  ),
                ),
              ),
            );
          } else {
            await tester.pump();
          }
          oldColor = color;
          final boundary =
              key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
          final image = (await tester.runAsync(() => boundary.toImage()))!;
          expect((image.width, image.height), (800, 600));
          final rgba = (await tester.runAsync(
            () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
          ))!;
          image.dispose();
          final ink = color == green ? 0x00ff00ff : 0x0000ffff;
          for (var y = 0; y < 600; y++) {
            for (var x = 0; x < 800; x++) {
              final inside =
                  visible && x >= 390 && x < 410 && y >= 290 && y < 310;
              final actual = rgba.getUint32((y * 800 + x) * 4);
              if (actual != (inside ? ink : 0xff0000ff)) {
                fail(
                  'visible=$visible color=$color unexpected pixel at ($x, $y): $actual',
                );
              }
            }
          }
        }
      },
    );
  }
}
