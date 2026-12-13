import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Directional elliptical corners move on the same superellipse clip layer',
    (tester) async {
      final boundaryKey = GlobalKey();
      final clipKey = GlobalKey();
      Layer? layer;
      for (final (direction, leftAlpha, rightAlpha) in [
        (TextDirection.ltr, 0, 255),
        (TextDirection.rtl, 255, 0),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: direction,
            child: Center(
              child: RepaintBoundary(
                key: boundaryKey,
                child: ClipRSuperellipse(
                  key: clipKey,
                  borderRadius: const BorderRadiusDirectional.only(
                    topStart: Radius.elliptical(16, 12),
                  ),
                  clipBehavior: Clip.antiAliasWithSaveLayer,
                  child: const RepaintBoundary(
                    child: AnnotatedRegion<String>(
                      value: 'corner',
                      child: SizedBox(
                        width: 40,
                        height: 30,
                        child: ColoredBox(color: ui.Color(0xff008000)),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        final clip =
            clipKey.currentContext!.findRenderObject()!
                as RenderClipRSuperellipse;
        expect(clip.debugLayer, isA<ClipRSuperellipseLayer>());
        layer ??= clip.debugLayer;
        expect(clip.debugLayer, same(layer));
        expect(layer!.find<String>(const ui.Offset(1, 1)), 'corner');
        expect(layer.find<String>(const ui.Offset(38, 1)), 'corner');
        expect(layer.find<String>(const ui.Offset(40, 1)), isNull);
        final boundary =
            boundaryKey.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final image = (await tester.runAsync(() => boundary.toImage()))!;
        expect((image.width, image.height), (40, 30));
        final pixels = (await tester.runAsync(
          () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
        ))!;
        image.dispose();
        int pixel(int x, int y) => pixels.getUint32((y * 40 + x) * 4);
        expect(pixel(1, 1), leftAlpha == 0 ? 0 : 0x008000ff);
        expect(pixel(38, 1), rightAlpha == 0 ? 0 : 0x008000ff);
        expect(pixel(20, 15), 0x008000ff);
      }
    },
  );
}
