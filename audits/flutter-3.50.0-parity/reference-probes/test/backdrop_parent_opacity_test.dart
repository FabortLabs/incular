import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Backdrop restore inside an opacity group', (tester) async {
    final key = GlobalKey();
    final frames = <int>[];
    for (final (mode, overlap, clipped) in [
      (ui.BlendMode.src, false, true),
      (ui.BlendMode.multiply, false, true),
      (ui.BlendMode.src, true, true),
      (ui.BlendMode.multiply, true, true),
      (ui.BlendMode.src, true, false),
      (ui.BlendMode.multiply, true, false),
    ]) {
      final backdrop = BackdropFilter(
        filter: const ui.ColorFilter.mode(
          ui.Color(0x80ff0000),
          ui.BlendMode.src,
        ),
        blendMode: mode,
        child: const Stack(
          children: [
            Positioned(
              left: 4,
              top: 3,
              width: 3,
              height: 4,
              child: ColoredBox(color: ui.Color(0xff00ff00)),
            ),
          ],
        ),
      );
      final panel = clipped ? ClipRect(child: backdrop) : backdrop;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox.square(
              dimension: 16,
              child: RepaintBoundary(
                key: key,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    const ColoredBox(color: ui.Color(0xff0000ff)),
                    Positioned(
                      left: 3,
                      top: 3,
                      width: 10,
                      height: 10,
                      child: Opacity(
                        opacity: 0.5,
                        child: overlap
                            ? Stack(
                                fit: StackFit.expand,
                                clipBehavior: Clip.none,
                                children: [
                                  panel,
                                  const Positioned(
                                    left: 4,
                                    top: 3,
                                    width: 3,
                                    height: 4,
                                    child: ColoredBox(
                                      color: ui.Color(0xffffff00),
                                    ),
                                  ),
                                ],
                              )
                            : panel,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final rgba = (await tester.runAsync(() async {
        final image = await boundary.toImage();
        try {
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          return List.generate(data.lengthInBytes, data.getUint8);
        } finally {
          image.dispose();
        }
      }))!;
      List<int> pixel(int x, int y) {
        final i = (y * 16 + x) * 4;
        return rgba.sublist(i, i + 4);
      }

      expect(pixel(0, 0), clipped ? [0, 0, 255, 255] : [64, 0, 191, 255]);
      expect(
        pixel(8, 7),
        overlap
            ? [128, 128, 126, 255]
            : mode == ui.BlendMode.src
            ? [0, 255, 0, 128]
            : [0, 0, 127, 255],
      );
      expect(
        pixel(4, 4),
        overlap
            ? [64, 0, 191, 255]
            : mode == ui.BlendMode.src
            ? [255, 0, 0, 64]
            : [0, 0, 191, 255],
      );
      frames.addAll(rgba);
    }
    final output = Platform.environment['INCULAR_BACKDROP_OPACITY_OUTPUT'];
    if (output != null) File(output).writeAsBytesSync(frames);
  });
}
