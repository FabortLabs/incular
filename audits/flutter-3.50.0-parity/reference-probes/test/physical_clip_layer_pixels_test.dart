import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const white = Color(0xffffffff);
const red = Color(0xffff0000);
const black = Color(0xff000000);
const radius = BorderRadius.all(Radius.circular(20));

Widget buildFixture(
  bool path,
  Clip? clip,
  double rotation,
  GlobalKey boundary,
) {
  const child = ColoredBox(
    color: white,
    child: RepaintBoundary(
      child: Center(
        child: SizedBox.square(dimension: 10, child: ColoredBox(color: black)),
      ),
    ),
  );
  const clipper = ShapeBorderClipper(
    shape: BeveledRectangleBorder(borderRadius: radius),
  );
  final Widget surface = switch ((path, clip)) {
    (false, null) => const PhysicalModel(
      borderRadius: radius,
      color: red,
      child: child,
    ),
    (true, null) => const PhysicalShape(
      clipper: clipper,
      color: red,
      child: child,
    ),
    (false, final clip?) => PhysicalModel(
      borderRadius: radius,
      color: red,
      clipBehavior: clip,
      child: child,
    ),
    (true, final clip?) => PhysicalShape(
      clipper: clipper,
      color: red,
      clipBehavior: clip,
      child: child,
    ),
  };
  return Directionality(
    textDirection: TextDirection.ltr,
    child: Center(
      child: RepaintBoundary(
        key: boundary,
        child: ColoredBox(
          color: white,
          child: Padding(
            padding: const EdgeInsets.all(100),
            child: SizedBox.square(
              dimension: 100,
              child: Transform.rotate(angle: rotation, child: surface),
            ),
          ),
        ),
      ),
    ),
  );
}

void main() {
  for (final path in [false, true]) {
    testWidgets('physical clip corner pixels, path=$path', (tester) async {
      final boundary = GlobalKey();
      for (final rotation in [0.0, 1.0]) {
        final redPixels = <Clip, int>{};
        for (final clip in [
          null,
          Clip.hardEdge,
          Clip.antiAlias,
          Clip.antiAliasWithSaveLayer,
        ]) {
          await tester.pumpWidget(buildFixture(path, clip, rotation, boundary));
          redPixels[clip ?? Clip.none] = (await tester.runAsync(() async {
            final render =
                boundary.currentContext!.findRenderObject()!
                    as RenderRepaintBoundary;
            final image = await render.toImage();
            try {
              expect((image.width, image.height), (300, 300));
              final bytes = (await image.toByteData(
                format: ui.ImageByteFormat.rawRgba,
              ))!;
              expect(bytes.getUint32(4 * (150 * 300 + 150)), 0x000000ff);
              expect(bytes.getUint32(0), 0xffffffff);
              var colored = 0;
              for (var y = 0; y < image.height; y++) {
                for (var x = 0; x < image.width; x++) {
                  final offset = 4 * (y * image.width + x);
                  if (bytes.getUint8(offset) > bytes.getUint8(offset + 1)) {
                    colored++;
                  }
                }
              }
              return colored;
            } finally {
              image.dispose();
            }
          }))!;
        }
        expect(
          redPixels[Clip.antiAlias],
          greaterThan(redPixels[Clip.antiAliasWithSaveLayer]!),
          reason:
              'expected reduced double-blended red fringe ($rotation): $redPixels',
        );
        if (rotation == 0.0) {
          expect(redPixels[Clip.antiAliasWithSaveLayer], 0);
        }
      }
    });
  }
}
