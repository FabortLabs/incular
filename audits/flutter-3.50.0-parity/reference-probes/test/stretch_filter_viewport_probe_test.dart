import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Initialized stretch shader samples across the whole viewport', (
    tester,
  ) async {
    expect(ui.ImageFilter.isShaderFilterSupported, isTrue);
    final key = GlobalKey();
    Widget scene(double strength) {
      return Directionality(
        textDirection: TextDirection.ltr,
        child: RepaintBoundary(
          key: key,
          child: StretchEffect(
            stretchStrength: strength,
            axis: Axis.vertical,
            child: Stack(
              alignment: Alignment.topCenter,
              children: [
                Container(height: 100),
                Container(height: 50, color: const Color(0xffff0000)),
              ],
            ),
          ),
        ),
      );
    }

    await tester.pumpWidget(scene(0));
    await tester.runAsync(() async {
      await ui.FragmentProgram.fromAsset('shaders/stretch_effect.frag');
      await Future<void>.delayed(const Duration(milliseconds: 20));
    });
    await tester.pumpWidget(scene(1));
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(key),
    );
    expect(boundary.size, const Size(800, 600));
    await tester.runAsync(() async {
      final image = await boundary.toImage();
      try {
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        final rgba = data.buffer.asUint8List();
        int alphaAt(int x, int y) => rgba[(y * image.width + x) * 4 + 3];
        expect(alphaAt(400, 100), 255);
        for (final x in [0, 400, 799]) {
          expect(alphaAt(x, 140), 255, reason: 'red band at x=$x');
          expect(alphaAt(x, 141), 0, reason: 'band ends at x=$x');
        }
        final path = Platform.environment['INCULAR_STRETCH_SHADER_PNG'];
        if (path != null) {
          final png = (await image.toByteData(format: ui.ImageByteFormat.png))!;
          File(path).writeAsBytesSync(png.buffer.asUint8List());
        }
      } finally {
        image.dispose();
      }
    });
  });

  testWidgets(
    'stretch warps pixels in both directions without moving hit targets',
    (tester) async {
      expect(ui.ImageFilter.isShaderFilterSupported, isTrue);
      final imageKey = GlobalKey();
      final hitKey = GlobalKey();
      var taps = 0;
      Widget scene(Axis axis, bool end, double strength) {
        final vertical = axis == Axis.vertical;
        final alignment = vertical
            ? (end ? Alignment.bottomCenter : Alignment.topCenter)
            : (end ? Alignment.centerRight : Alignment.centerLeft);
        return Directionality(
          textDirection: TextDirection.ltr,
          child: RepaintBoundary(
            key: imageKey,
            child: StretchEffect(
              stretchStrength: strength,
              axis: axis,
              child: Align(
                alignment: alignment,
                child: GestureDetector(
                  key: hitKey,
                  behavior: HitTestBehavior.opaque,
                  onTap: () => taps++,
                  child: SizedBox(
                    width: vertical ? 800 : 50,
                    height: vertical ? 50 : 600,
                    child: const ColoredBox(color: Color(0xffff0000)),
                  ),
                ),
              ),
            ),
          ),
        );
      }

      await tester.pumpWidget(scene(Axis.vertical, false, 0));
      await tester.runAsync(() async {
        await ui.FragmentProgram.fromAsset('shaders/stretch_effect.frag');
        await Future<void>.delayed(const Duration(milliseconds: 20));
      });
      final firstElement = hitKey.currentContext;
      for (final (axis, strength, expected) in [
        (Axis.vertical, 0.25, 71),
        (Axis.vertical, 0.5, 94),
        (Axis.vertical, 1.0, 141),
        (Axis.horizontal, 0.25, 72),
        (Axis.horizontal, 0.5, 95),
        (Axis.horizontal, 1.0, 144),
      ]) {
        for (final end in [false, true]) {
          final vertical = axis == Axis.vertical;
          final length = vertical ? 600 : 800;
          await tester.pumpWidget(scene(axis, end, end ? -strength : strength));
          expect(hitKey.currentContext, same(firstElement));
          final boundary = tester.renderObject<RenderRepaintBoundary>(
            find.byKey(imageKey),
          );
          await tester.runAsync(() async {
            final image = await boundary.toImage();
            try {
              final bytes = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              for (var distance = 0; distance < length; distance++) {
                final position = end ? length - 1 - distance : distance;
                final index = vertical
                    ? position * image.width + 400
                    : 300 * image.width + position;
                final color = distance < expected ? 0xff0000ff : 0;
                expect(
                  bytes.getUint32(index * 4),
                  color,
                  reason:
                      'axis=$axis, strength=$strength, end=$end, distance=$distance',
                );
              }
            } finally {
              image.dispose();
            }
          });

          ui.Offset pointAt(double distance) {
            final along = end ? length - distance : distance;
            return vertical ? ui.Offset(400, along) : ui.Offset(along, 300);
          }

          final before = taps;
          await tester.tapAt(
            pointAt(60),
          ); // Visibly red, outside the original 50px hit target.
          expect(taps, before);
          await tester.tapAt(pointAt(30));
          expect(taps, before + 1);
        }
      }
    },
  );
}
