import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'independent retained images keep their own opacity source pixels',
    (tester) async {
      final first = GlobalKey();
      final second = GlobalKey();
      Widget target(Key key, Color color) => RepaintBoundary(
        key: key,
        child: SizedBox.square(
          dimension: 10,
          child: Opacity(opacity: 0.5, child: ColoredBox(color: color)),
        ),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                target(first, const Color(0xffff0000)),
                target(second, const Color(0xff0000ff)),
              ],
            ),
          ),
        ),
      );
      await tester.runAsync(() async {
        final images = await Future.wait([
          (first.currentContext!.findRenderObject()! as RenderRepaintBoundary)
              .toImage(),
          (second.currentContext!.findRenderObject()! as RenderRepaintBoundary)
              .toImage(),
        ]);
        try {
          for (final (image, expected, straight) in [
            (images[0], 0x80000080, 0xff000080),
            (images[1], 0x00008080, 0x0000ff80),
            (images[0], 0x80000080, 0xff000080),
          ]) {
            expect((image.width, image.height), (10, 10));
            final ByteData? bytes = await image.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            );
            expect(bytes!.getUint32(4 * (5 * 10 + 5)), expected);
            final raw = await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            );
            expect(raw!.getUint32(4 * (5 * 10 + 5)), straight);
          }
        } finally {
          for (final image in images) {
            image.dispose();
          }
        }
      });
    },
  );
}
