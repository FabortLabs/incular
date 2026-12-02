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
}
