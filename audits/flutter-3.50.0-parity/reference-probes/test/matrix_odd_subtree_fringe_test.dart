import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a half-scale subtree does not extend its bottom fringe when an offscreen sibling makes the source odd',
    (tester) async {
      Future<List<int>> sample(bool marker) async {
        final key = GlobalKey();
        await tester.pumpWidget(
          RepaintBoundary(
            key: key,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 40,
                height: 40,
                child: ImageFiltered(
                  imageFilter: ui.ImageFilter.matrix(
                    Matrix4.diagonal3Values(0.5, 0.5, 1).storage,
                  ),
                  child: Stack(
                    textDirection: TextDirection.ltr,
                    clipBehavior: Clip.none,
                    children: [
                      const Positioned(
                        left: 8,
                        top: 16,
                        width: 16,
                        height: 16,
                        child: ColoredBox(color: Color(0xff0000ff)),
                      ),
                      if (marker)
                        const Positioned(
                          left: 0,
                          top: -1,
                          width: 2,
                          height: 1,
                          child: ColoredBox(color: Color(0xffff0000)),
                        ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        );
        final box = tester.renderObject<RenderRepaintBoundary>(find.byKey(key));
        return (await tester.runAsync(() async {
          final image = await box.toImage();
          try {
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            ))!;
            int alpha(int x, int y) =>
                data.getUint8((y * image.width + x) * 4 + 3);
            return [alpha(8, 14), alpha(8, 15), alpha(8, 16), alpha(8, 17)];
          } finally {
            image.dispose();
          }
        }))!;
      }

      final control = await sample(false);
      final shifted = await sample(true);
      expect(control, [255, 255, 0, 0]);
      expect(shifted, control);
    },
  );
}
