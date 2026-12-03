import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'shrink-wrap bounce clips tiles without clipping translucent siblings',
    (tester) async {
      for (final constrained in [false, true]) {
        final controller = ScrollController();
        final boundary = GlobalKey();
        final upper = constrained ? 250 : 240;
        Widget sibling() => const Opacity(
          opacity: 0.5,
          child: SizedBox(
            height: 100,
            width: double.infinity,
            child: ColoredBox(color: Color(0xff00b0ff)),
          ),
        );
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MediaQuery(
              data: const MediaQueryData(),
              child: RepaintBoundary(
                key: boundary,
                child: ColoredBox(
                  color: const Color(0xff000000),
                  child: Column(
                    children: [
                      sibling(),
                      SizedBox(
                        height: constrained ? 150 : null,
                        child: ColoredBox(
                          color: const Color(0xfff44336),
                          child: ListView.builder(
                            controller: controller,
                            shrinkWrap: true,
                            itemExtent: 14,
                            physics: const BouncingScrollPhysics(
                              parent: AlwaysScrollableScrollPhysics(),
                            ),
                            itemCount: 10,
                            itemBuilder: (_, index) => ColoredBox(
                              key: ValueKey(index),
                              color: const Color(0xff1ce647),
                            ),
                          ),
                        ),
                      ),
                      sibling(),
                    ],
                  ),
                ),
              ),
            ),
          ),
        );

        Future<void> checkPixels(bool bouncing) async {
          final render =
              boundary.currentContext!.findRenderObject()!
                  as RenderRepaintBoundary;
          final data = (await tester.runAsync(() async {
            final image = await render.toImage();
            try {
              expect((image.width, image.height), (800, 600));
              return (await image.toByteData(
                format: ui.ImageByteFormat.rawRgba,
              ))!;
            } finally {
              image.dispose();
            }
          }))!;
          for (int y = 0; y < 600; y++) {
            final expected = switch (y) {
              < 100 => 0x005880ff,
              _ when y >= upper + 100 => 0x000000ff,
              _ when y >= upper => 0x005880ff,
              _ when (bouncing ? y >= 200 : y < 240) => 0x1ce647ff,
              _ => 0xf44336ff,
            };
            for (int x = 0; x < 800; x++) {
              final actual = data.getUint32(4 * (y * 800 + x));
              if (actual != expected) {
                fail(
                  'constrained=$constrained bouncing=$bouncing ($x,$y): '
                  '${actual.toRadixString(16)} != ${expected.toRadixString(16)}',
                );
              }
            }
          }
        }

        expect(controller.offset, 0);
        await checkPixels(false);
        final gesture = await tester.startGesture(const Offset(400, 107));
        await gesture.moveBy(const Offset(0, 100));
        await tester.pump();
        expect(controller.offset, -100);
        await checkPixels(true);
        await gesture.up();
        await tester.pumpAndSettle();
        expect(controller.offset, 0);
        await checkPixels(false);
        await tester.pumpWidget(const SizedBox());
        controller.dispose();
      }
    },
  );
}
