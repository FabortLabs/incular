import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final perspective in [false, true]) {
    testWidgets(
      'zero depth collapses paint but preserves planar pointer hits: $perspective',
      (tester) async {
        const boundary = ValueKey('capture');
        const target = ValueKey('target');
        final received = <Offset>[];
        final contact = perspective
            ? const Offset(18, 20)
            : const Offset(13, 20);
        final local = perspective ? const Offset(16, 10) : const Offset(3, 5);

        Widget scene(double depth) => Align(
          alignment: Alignment.topLeft,
          child: RepaintBoundary(
            key: boundary,
            child: SizedBox(
              width: 80,
              height: 80,
              child: Directionality(
                textDirection: TextDirection.ltr,
                child: Stack(
                  children: [
                    Positioned(
                      left: 10,
                      top: 15,
                      child: Transform(
                        transform: Matrix4.diagonal3Values(1, 1, depth)
                          ..setEntry(3, 0, perspective ? 1 / 16 : 0),
                        child: Listener(
                          key: target,
                          behavior: HitTestBehavior.opaque,
                          onPointerDown: (event) =>
                              received.add(event.localPosition),
                          child: const SizedBox(
                            width: 20,
                            height: 30,
                            child: ColoredBox(color: Color(0xFFFF0000)),
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        );

        RenderBox? previous;
        for (final depth in [0.0, 1.0, 0.0, 1.0]) {
          await tester.pumpWidget(scene(depth));
          final box = tester.renderObject<RenderBox>(find.byKey(target));
          expect(box, same(previous ?? box));
          previous = box;
          expect(box.size, const Size(20, 30));
          await tester.tapAt(contact);
          expect(received.removeLast(), local);
          expect(received, isEmpty);

          final capture = tester.renderObject<RenderRepaintBoundary>(
            find.byKey(boundary),
          );
          const sample = Offset(15, 23);
          final alpha = await tester.runAsync(() async {
            final image = await capture.toImage();
            final pixels = (await image.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            ))!;
            final alpha = pixels.getUint8(
              (sample.dy.toInt() * image.width + sample.dx.toInt()) * 4 + 3,
            );
            image.dispose();
            return alpha;
          });
          expect(alpha, depth == 0 ? 0 : 255);
        }
      },
    );
  }
}
