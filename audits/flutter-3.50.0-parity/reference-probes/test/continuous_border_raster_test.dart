import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

// These are the exact radii and fill colors from the seven pinned
// continuous_rectangle_border_test.dart raster cases.
const cases = <(int, BorderRadius)>[
  (0xff2979ff, BorderRadius.all(Radius.circular(28))),
  (
    0xffc8e6c9,
    BorderRadius.only(
      topLeft: Radius.elliptical(100, 200),
      topRight: Radius.circular(350),
      bottomLeft: Radius.elliptical(2000, 100),
      bottomRight: Radius.circular(700),
    ),
  ),
  (0xffa5d6a7, BorderRadius.only(topLeft: Radius.elliptical(100, 200))),
  (0xff81c784, BorderRadius.only(topRight: Radius.circular(350))),
  (0xff66bb6a, BorderRadius.only(bottomLeft: Radius.elliptical(2000, 100))),
  (0xff4caf50, BorderRadius.only(bottomRight: Radius.circular(700))),
  (0xffff1744, BorderRadius.all(Radius.circular(50))),
];

void main() {
  testWidgets('capture the seven continuous rectangle border frames', (tester) async {
    final key = GlobalKey();
    final archive = BytesBuilder();
    for (final (argb, radii) in cases) {
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: DecoratedBox(
            decoration: ShapeDecoration(
              color: Color(argb),
              shape: ContinuousRectangleBorder(borderRadius: radii),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(key));
      final packed = (await tester.runAsync(() async {
        final frame = await boundary.toImage();
        try {
          expect((frame.width, frame.height), (800, 600));
          final raw = (await frame.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
          final alpha = Uint8List(frame.width * frame.height);
          for (var i = 0; i < alpha.length; i++) {
            alpha[i] = raw.getUint8(i * 4 + 3);
          }
          expect(alpha.contains(0), isTrue, reason: 'the rounded outline leaves clear pixels');
          final opaque = alpha.indexOf(255);
          expect(opaque, isNonNegative);
          expect(
            [for (var channel = 0; channel < 3; channel++) raw.getUint8(4 * opaque + channel)],
            [(argb >> 16) & 255, (argb >> 8) & 255, argb & 255],
          );
          return ZLibEncoder(level: 9).convert(alpha);
        } finally {
          frame.dispose();
        }
      }))!;
      archive
        ..add((ByteData(4)..setUint32(0, packed.length, Endian.little)).buffer.asUint8List())
        ..add(packed);
    }
    File('continuous-border-alpha.zlib').writeAsBytesSync(archive.takeBytes());
  });
}
