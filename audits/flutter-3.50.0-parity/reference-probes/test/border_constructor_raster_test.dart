import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const background = Color(0xff335577);
const fill = Color(0xffeaac8b);
const white = Color(0xffffffff);
const black = Color(0xff000000);
const accent = Color(0xffdc143c);
const defaultSide = BorderSide();
const whiteSide = BorderSide(color: white);
const thickSide = BorderSide(color: accent, width: 2);

void main() {
  testWidgets('Border constructors draw only the requested physical sides', (
    tester,
  ) async {
    final directory = Platform.environment['INCULAR_BORDER_CONSTRUCTOR_DIR'];
    if (directory != null) Directory(directory).createSync(recursive: true);

    for (final (name, border, vertical, horizontal) in [
      ('all', const Border.fromBorderSide(defaultSide), black, black),
      (
        'mixed',
        const Border.symmetric(vertical: whiteSide, horizontal: defaultSide),
        white,
        black,
      ),
      ('vertical', const Border.symmetric(vertical: thickSide), accent, fill),
      (
        'horizontal',
        const Border.symmetric(horizontal: thickSide),
        fill,
        accent,
      ),
      ('none', const Border(), fill, fill),
    ]) {
      final key = GlobalKey();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: RepaintBoundary(
              key: key,
              child: SizedBox(
                width: 120,
                height: 80,
                child: ColoredBox(
                  color: background,
                  child: Center(
                    child: DecoratedBox(
                      decoration: BoxDecoration(color: fill, border: border),
                      child: const SizedBox(width: 80, height: 48),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final layer = tester.renderObject<RenderRepaintBoundary>(find.byKey(key));
      await tester.runAsync(() async {
        for (final ratio in [1, 2]) {
          final image = await layer.toImage(pixelRatio: ratio.toDouble());
          try {
            expect((image.width, image.height), (120 * ratio, 80 * ratio));
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            int argb(int x, int y) {
              final i = (y * ratio * image.width + x * ratio) * 4;
              return data.getUint8(i + 3) << 24 |
                  data.getUint8(i) << 16 |
                  data.getUint8(i + 1) << 8 |
                  data.getUint8(i + 2);
            }

            expect(argb(19, 40), background.toARGB32());
            expect(argb(20, 40), vertical.toARGB32());
            expect(argb(99, 40), vertical.toARGB32());
            expect(argb(60, 16), horizontal.toARGB32());
            expect(argb(60, 63), horizontal.toARGB32());
            expect(argb(60, 40), fill.toARGB32());
            if (directory != null) {
              final png = (await image.toByteData(
                format: ui.ImageByteFormat.png,
              ))!;
              File('$directory/$name-$ratio.png')
                  .writeAsBytesSync(png.buffer.asUint8List());
            }
          } finally {
            image.dispose();
          }
        }
      });
    }
  });
}
