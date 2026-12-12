import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Logo paints the same interior beam, margin and alpha at DPR 1 and 2',
      (tester) async {
    const logo = FlutterLogoDecoration();
    final cases = [
      (logo, 20, 255),
      (const FlutterLogoDecoration(margin: EdgeInsets.all(20)), 40, 255),
      (FlutterLogoDecoration.lerp(null, logo, .5)!, 20, 128),
    ];
    for (final (decoration, interiorY, alpha) in cases) {
      final key = GlobalKey();
      await tester.pumpWidget(Directionality(
        textDirection: TextDirection.ltr,
        child: Center(child: RepaintBoundary(
          key: key,
          child: SizedBox(
            width: 200,
            height: 200,
            child: DecoratedBox(decoration: decoration),
          ),
        )),
      ));
      final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(key));
      for (final scale in [1, 2]) {
        final samples = await tester.runAsync(() async {
          final image = await boundary.toImage(pixelRatio: scale.toDouble());
          try {
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            return [(130, interiorY), if (interiorY == 40) (130, 20), (20, 180)]
                .map((point) {
              final (x, y) = point;
              final index = (y * scale * image.width + x * scale) * 4;
              return List.generate(4, (channel) => data.getUint8(index + channel));
            }).toList();
          } finally {
            image.dispose();
          }
        });
        expect(samples!.first.last, alpha);
        if (alpha == 255) {
          expect(samples.first, [84, 197, 248, 255]);
        }
        expect(samples.skip(1), everyElement([0, 0, 0, 0]));
      }
    }
  });
}
