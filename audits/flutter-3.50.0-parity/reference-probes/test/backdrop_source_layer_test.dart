import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class HalfPixelEdge extends CustomClipper<ui.Rect> {
  const HalfPixelEdge();

  @override
  ui.Rect getClip(ui.Size size) =>
      ui.Rect.fromLTRB(0.5, 0, size.width, size.height);

  @override
  bool shouldReclip(HalfPixelEdge oldClipper) => false;
}

void main() {
  testWidgets('A backdrop source mode replaces the whole filtered group', (
    tester,
  ) async {
    final key = GlobalKey();
    final frames = <int>[];
    for (final (mode, soft, childKind) in [
      (ui.BlendMode.srcOver, false, 0),
      (ui.BlendMode.src, false, 0),
      (ui.BlendMode.src, true, 0),
      (ui.BlendMode.src, false, 1),
      (ui.BlendMode.src, false, 2),
      (ui.BlendMode.src, false, 3),
      (ui.BlendMode.multiply, false, 0),
      (ui.BlendMode.multiply, true, 0),
      (ui.BlendMode.screen, false, 0),
      (ui.BlendMode.screen, true, 0),
    ]) {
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
                      child: ClipRect(
                        clipBehavior: soft
                            ? ui.Clip.antiAlias
                            : ui.Clip.hardEdge,
                        clipper: soft ? const HalfPixelEdge() : null,
                        child: BackdropFilter(
                          filter: childKind == 3
                              ? ui.ImageFilter.matrix(
                                  Float64List.fromList([
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    1,
                                    0,
                                    0,
                                    0,
                                    0,
                                    1,
                                  ]),
                                )
                              : const ui.ColorFilter.mode(
                                  ui.Color(0x80ff0000),
                                  ui.BlendMode.src,
                                ),
                          blendMode: mode,
                          child: childKind == 1
                              ? const SizedBox.expand()
                              : Stack(
                                  children: [
                                    Positioned(
                                      left: soft ? 0 : 4,
                                      top: 3,
                                      width: 3,
                                      height: 4,
                                      child: childKind == 2
                                          ? ClipRect(
                                              child: BackdropFilter(
                                                filter:
                                                    const ui.ColorFilter.mode(
                                                      ui.Color(0x8000ff00),
                                                      ui.BlendMode.srcIn,
                                                    ),
                                                child: const SizedBox.expand(),
                                              ),
                                            )
                                          : const ColoredBox(
                                              color: ui.Color(0xff00ff00),
                                            ),
                                    ),
                                  ],
                                ),
                        ),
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

      expect(pixel(0, 0), [0, 0, 255, 255]);
      expect(pixel(soft ? 4 : 8, 7), switch (childKind) {
        1 => [255, 0, 0, 128],
        2 => [153, 102, 0, 160],
        _ => switch (mode) {
          ui.BlendMode.multiply => [0, 0, 0, 255],
          ui.BlendMode.screen => [0, 255, 255, 255],
          _ => [0, 255, 0, 255],
        },
      });
      if (soft) {
        expect(pixel(3, 7), switch (mode) {
          ui.BlendMode.multiply => [0, 0, 127, 255],
          ui.BlendMode.screen => [0, 128, 255, 255],
          _ => [0, 128, 127, 255],
        });
      }
      expect(
        pixel(4, 4),
        childKind == 3
            ? [0, 0, 0, 0]
            : switch (mode) {
                ui.BlendMode.src => [255, 0, 0, 128],
                ui.BlendMode.multiply => [0, 0, 127, 255],
                ui.BlendMode.screen => [128, 0, 255, 255],
                _ => [128, 0, 127, 255],
              },
        reason: '$mode',
      );
      frames.addAll(rgba);
    }
    final output = Platform.environment['INCULAR_BACKDROP_SOURCE_OUTPUT'];
    if (output != null) File(output).writeAsBytesSync(frames);
  });
}
