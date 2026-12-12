import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a missing state border never leaves a hairline', (tester) async {
    final key = GlobalKey();
    const blue = WidgetStateBorderSide.fromMap({
      WidgetState.hovered: BorderSide(color: Color(0xff0000ff), width: 4),
    });
    const absent = WidgetStatePropertyAll<BorderSide?>(null);
    const idle = <WidgetState>{};
    const hovered = <WidgetState>{WidgetState.hovered};
    BorderSide? resolve(double t, Set<WidgetState> states) =>
        WidgetStateBorderSide.lerp(absent, blue, t)!.resolve(states);
    final returning = WidgetStateBorderSide.lerp(
      blue,
      absent,
      1,
    )!.resolve(hovered);
    for (final dpr in [1, 2]) {
      List<int>? baseline;
      for (final (side, width, midpointRed) in [
        (null, 0, null),
        (resolve(0, hovered), 0, null),
        (resolve(0.5, hovered), 2, 128),
        (const BorderSide(color: Color(0x800000ff), width: 2), 2, 127),
        (resolve(1, hovered), 4, null),
        (resolve(1, idle), 0, null),
        (resolve(1, hovered), 4, null),
        (returning, 0, null),
        (null, 0, null),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: RepaintBoundary(
                key: key,
                child: SizedBox.square(
                  dimension: 60,
                  child: ColoredBox(
                    color: const Color(0xff000000),
                    child: Center(
                      child: Container(
                        width: 40,
                        height: 40,
                        decoration: BoxDecoration(
                          color: const Color(0xffffffff),
                          border: side == null
                              ? null
                              : Border.fromBorderSide(side),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(key),
        );
        final bytes = (await tester.runAsync(() async {
          final image = await boundary.toImage(pixelRatio: dpr.toDouble());
          try {
            expect((image.width, image.height), (60 * dpr, 60 * dpr));
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            ))!;
            return data.buffer.asUint8List(
              data.offsetInBytes,
              data.lengthInBytes,
            );
          } finally {
            image.dispose();
          }
        }))!;
        baseline ??= bytes;
        if (width == 0) {
          expect(
            bytes,
            orderedEquals(baseline),
            reason: 'side=$side, dpr=$dpr',
          );
        }
        for (var x = 8 * dpr; x < 52 * dpr; x++) {
          final start = (30 * dpr * 60 * dpr + x) * 4;
          final pixel = bytes.sublist(start, start + 4);
          final inside = x >= 10 * dpr && x < 50 * dpr;
          final border = x < (10 + width) * dpr || x >= (50 - width) * dpr;
          final reason = 'x=$x, dpr=$dpr, side=$side';
          if (!inside) {
            expect(pixel, [0, 0, 0, 255], reason: reason);
          } else if (border && width == 4) {
            expect(pixel, [0, 0, 255, 255], reason: reason);
          } else if (border && width == 2) {
            expect(pixel, [midpointRed, midpointRed, 255, 255], reason: reason);
          } else {
            expect(pixel, [255, 255, 255, 255], reason: reason);
          }
        }
      }
    }
  });
}
