import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('An omitted backdrop blur tile mode mirrors at the target edge', (
    tester,
  ) async {
    const key = ValueKey('capture');
    Future<List<int>> row(ui.TileMode? tileMode) async {
      final filter = ui.ImageFilter.blur(sigmaX: 4, tileMode: tileMode);
      await tester.pumpWidget(
        Align(
          alignment: Alignment.topLeft,
          child: RepaintBoundary(
            key: key,
            child: SizedBox(
              width: 24,
              height: 16,
              child: Directionality(
                textDirection: TextDirection.ltr,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    const ColoredBox(color: Color(0xff0000ff)),
                    const Positioned(
                      left: 0,
                      top: 0,
                      bottom: 0,
                      width: 3,
                      child: ColoredBox(color: Color(0xffff0000)),
                    ),
                    ClipRect(
                      child: BackdropFilter(
                        filter: filter,
                        blendMode: BlendMode.src,
                        child: const SizedBox.expand(),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      return (await tester.runAsync(() async {
        final image = await boundary.toImage();
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        final samples = List<int>.generate(
          24,
          (x) => data.getUint32((8 * image.width + x) * 4),
        );
        image.dispose();
        return samples;
      }))!;
    }

    final omitted = await row(null);
    final mirror = await row(ui.TileMode.mirror);
    final decal = await row(ui.TileMode.decal);
    final clamp = await row(ui.TileMode.clamp);
    expect(omitted, mirror);
    expect(mirror[0], 0x82007dff);
    expect(decal[0], 0x7b00848b);
    expect(clamp[0], 0xb70048ff);
  });
}
