import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'retained directional decorations move only their intended paint',
    (tester) async {
      const decoration = ValueKey('decoration');
      final boundary = GlobalKey();
      const blue = Color(0xFF0000FF);
      const green = Color(0xFF00FF00);
      const clear = Color(0);
      final samples = [(1, 1), (58, 1), (1, 20), (58, 20), (4, 20), (55, 20)];
      Element? mounted;
      RenderObject? render;
      for (final (kind, direction, expected) in [
        (0, TextDirection.ltr, [blue, blue, blue, blue, blue, blue]),
        (1, TextDirection.ltr, [clear, blue, blue, blue, blue, blue]),
        (1, TextDirection.rtl, [blue, clear, blue, blue, blue, blue]),
        (2, TextDirection.rtl, [blue, green, blue, green, blue, blue]),
        (2, TextDirection.ltr, [green, blue, green, blue, blue, blue]),
        (0, TextDirection.ltr, [blue, blue, blue, blue, blue, blue]),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: direction,
            child: Center(
              child: RepaintBoundary(
                key: boundary,
                child: SizedBox(
                  width: 60,
                  height: 40,
                  child: DecoratedBox(
                    key: decoration,
                    decoration: BoxDecoration(
                      color: blue,
                      borderRadius: kind == 1
                          ? const BorderRadiusDirectional.only(
                              topStart: Radius.elliptical(16, 8),
                            )
                          : null,
                      border: kind == 2
                          ? const BorderDirectional(
                              start: BorderSide(color: green, width: 3),
                            )
                          : null,
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        final found = find.byKey(decoration);
        mounted ??= tester.element(found);
        render ??= tester.renderObject(found);
        expect(tester.element(found), same(mounted));
        expect(tester.renderObject(found), same(render));
        final image = await tester.runAsync(
          () =>
              (boundary.currentContext!.findRenderObject()!
                      as RenderRepaintBoundary)
                  .toImage(),
        );
        expect((image!.width, image.height), (60, 40));
        final data = (await tester.runAsync(
          () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
        ))!;
        for (var index = 0; index < samples.length; index++) {
          final (x, y) = samples[index];
          final argb = expected[index].toARGB32();
          final rgba = ((argb & 0xFFFFFF) << 8) | (argb >> 24);
          expect(
            data.getUint32((y * 60 + x) * 4),
            rgba,
            reason: 'kind $kind, $direction, pixel ($x, $y)',
          );
        }
        image.dispose();
      }
    },
  );
}
