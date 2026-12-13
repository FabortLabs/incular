import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Restoring isolated opacity over a premultiplied destination', (
    tester,
  ) async {
    final key = GlobalKey();
    final samples = <int>[];
    for (final rgba in [0xff1f81ff, 0x80ff41c0, 0x00000000]) {
      for (final source in [0xffe5aa00, 0x80e5aa00, 0x11ff801f]) {
        for (final opacity in [0.1, 0.25, 0.5, 0.75, 0.9]) {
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
                        ColoredBox(color: ui.Color(rgba)),
                        Opacity(
                          opacity: opacity,
                          child: Stack(
                            fit: StackFit.expand,
                            children: [
                              const Positioned(
                                left: 2,
                                top: 2,
                                width: 6,
                                height: 8,
                                child: ColoredBox(color: ui.Color(0xff00ff00)),
                              ),
                              Positioned(
                                left: 7,
                                top: 3,
                                width: 6,
                                height: 8,
                                child: ColoredBox(color: ui.Color(source)),
                              ),
                            ],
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
          final measured = (await tester.runAsync(() async {
            final image = await boundary.toImage();
            try {
              final data = (await image.toByteData(
                format: ui.ImageByteFormat.rawRgba,
              ))!;
              const i = (6 * 16 + 9) * 4;
              return List.generate(4, (n) => data.getUint8(i + n));
            } finally {
              image.dispose();
            }
          }))!;
          List<int> premul(int value) {
            final a = value >>> 24;
            return [
              (((value >>> 16) & 255) * a / 255).round(),
              (((value >>> 8) & 255) * a / 255).round(),
              ((value & 255) * a / 255).round(),
              a,
            ];
          }

          final dst = premul(rgba);
          final src = premul(source);
          final s = (opacity * 255).round() + 1;
          final v = 65535 - src[3] * s;
          final d = (v + (v >> 8)) >> 8;
          final predicted = List.generate(
            4,
            (n) => (src[n] * s + dst[n] * d) >> 8,
          );
          expect(
            measured,
            predicted,
            reason:
                'destination ${rgba.toRadixString(16)}, source ${source.toRadixString(16)}, opacity $opacity',
          );
          samples.addAll(measured);
        }
      }
    }
    final output = Platform.environment['INCULAR_OPACITY_RESTORE_OUTPUT'];
    if (output != null) {
      File(output).writeAsBytesSync(samples);
    }
  });
}
