import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Clear blends only glyph-covered pixels even at half icon opacity',
    (WidgetTester tester) async {
      const family = 'ParityClearIcon';
      final file = Platform.environment['INCULAR_FLUTTER_VARIABLE_FONT']!;
      final loader = FontLoader(family)
        ..addFont(
          Future<ByteData>.value(
            ByteData.sublistView(File(file).readAsBytesSync()),
          ),
        );
      await loader.load();

      Future<Uint8List> capture({
        required bool clear,
        bool shadow = false,
      }) async {
        final key = GlobalKey();
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: RepaintBoundary(
                key: key,
                child: SizedBox.square(
                  dimension: 80,
                  child: Stack(
                    children: [
                      if (clear)
                        const Positioned.fill(
                          child: ColoredBox(color: Color(0xff21a599)),
                        ),
                      Center(
                        child: IconTheme(
                          data: IconThemeData(opacity: clear ? 0.5 : 1),
                          child: Icon(
                            const IconData(0x48, fontFamily: family),
                            size: 48,
                            blendMode: clear ? BlendMode.clear : null,
                            shadows: shadow
                                ? const [
                                    Shadow(
                                      color: Color(0xff000000),
                                      offset: Offset(7, 6),
                                      blurRadius: 5,
                                    ),
                                  ]
                                : null,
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
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(key),
        );
        return (await tester.runAsync(() async {
          final result = await boundary.toImage();
          try {
            final data = await result.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            );
            return Uint8List.fromList(data!.buffer.asUint8List());
          } finally {
            result.dispose();
          }
        }))!;
      }

      List<int> alpha(Uint8List pixels) => [
        for (var i = 3; i < pixels.length; i += 4) pixels[i],
      ];
      final mask = alpha(await capture(clear: false));
      final cleared = alpha(await capture(clear: true));
      final shadowed = await capture(clear: true, shadow: true);
      final shadowedAlpha = alpha(shadowed);
      expect(mask.length, 80 * 80);
      expect(cleared.length, mask.length);
      expect(mask.where((pixel) => pixel == 255).length, greaterThan(50));
      expect(
        mask.where((pixel) => pixel > 0 && pixel < 255).length,
        greaterThan(10),
      );
      expect(mask.where((pixel) => pixel == 0).length, greaterThan(1000));
      var maximumDifference = 0;
      var shadowOutsideGlyph = 0;
      for (var i = 0; i < mask.length; i++) {
        final error = (cleared[i] - (255 - mask[i])).abs();
        if (error > maximumDifference) maximumDifference = error;
        expect(shadowedAlpha[i], closeTo(255 - mask[i], 1));
        if (mask[i] == 0 && shadowed[4 * i + 1] < 165) shadowOutsideGlyph++;
      }
      expect(maximumDifference, lessThanOrEqualTo(1));
      expect(shadowOutsideGlyph, greaterThan(50));
    },
  );
}
