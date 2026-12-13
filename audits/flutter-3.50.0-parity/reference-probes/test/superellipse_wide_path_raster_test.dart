// Authored probe: retain true superellipse fill geometry instead of the
// pinned Linux Skia dispatcher substituting a rounded rectangle for fills.
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class WideSuperellipsePainter extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    canvas.clipRect(Offset.zero & size);
    final rectangle = Rect.fromLTWH(750 - 1e5, 50, 1e5, 500);
    const shape = RoundedSuperellipseBorder(
      side: BorderSide(color: Color(0xffff0000)),
      borderRadius: BorderRadius.only(
        topRight: Radius.circular(100),
        bottomRight: Radius.circular(30),
      ),
    );
    canvas.drawPath(shape.getOuterPath(rectangle), Paint()..color = const Color(0xff787878));
    shape.paint(canvas, rectangle);
  }

  @override
  bool shouldRepaint(WideSuperellipsePainter oldDelegate) => false;
}

void main() {
  testWidgets('a wide clipped shape preserves the superellipse path for its fill', (tester) async {
    final boundary = GlobalKey();
    await tester.pumpWidget(
      RepaintBoundary(
        key: boundary,
        child: CustomPaint(painter: WideSuperellipsePainter()),
      ),
    );
    final render = tester.renderObject<RenderRepaintBoundary>(find.byKey(boundary));
    await tester.runAsync(() async {
      final image = await render.toImage(pixelRatio: 3);
      try {
        expect((image.width, image.height), (2400, 1800));
        final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
        // The original raster-only Linux Skia fallback paints grey here.
        // The real superellipse path excludes this point.
        expect(bytes.getUint8((153 * image.width + 1964) * 4 + 3), lessThan(32));
        final packed = ZLibEncoder(level: 9).convert(bytes.buffer.asUint8List());
        final header = ByteData(12)
          ..setUint32(0, image.width, Endian.little)
          ..setUint32(4, image.height, Endian.little)
          ..setUint32(8, packed.length, Endian.little);
        File('superellipse-wide-path-dpr3-rgba.zlib').writeAsBytesSync(
          (BytesBuilder()
                ..add(header.buffer.asUint8List())
                ..add(packed))
              .takeBytes(),
        );
      } finally {
        image.dispose();
      }
    });
  });
}
