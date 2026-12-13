import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

const Color fill = Color(0xffff0000);
const Color background = Color(0xffffffff);

Future<ByteData> capture(bool reverse, Size size, int ratio) async {
  const List<OutlinedBorder> shapes = <OutlinedBorder>[
    RoundedRectangleBorder(),
    StadiumBorder(),
    CircleBorder(),
    OvalBorder(),
    StarBorder(),
  ];
  final ui.PictureRecorder recorder = ui.PictureRecorder();
  final Canvas canvas = Canvas(recorder)..scale(ratio.toDouble());
  canvas.drawRect(
    const Rect.fromLTWH(0, 0, 320, 280),
    Paint()..color = background,
  );
  for (int row = 0; row < 5; row += 1) {
    for (int col = 0; col < 5; col += 1) {
      final ShapeBorder shape = OutlinedBorder.lerp(
        shapes[reverse ? col : row],
        shapes[reverse ? row : col],
        reverse ? 0.75 : 0.25,
      )!;
      final BoxPainter painter = ShapeDecoration(
        shape: shape,
        color: fill,
      ).createBoxPainter(() {});
      painter.paint(
        canvas,
        Offset(
          col * 64 + (64 - size.width) / 2,
          row * 56 + (56 - size.height) / 2,
        ),
        ImageConfiguration(size: size),
      );
      painter.dispose();
    }
  }
  final ui.Picture picture = recorder.endRecording();
  final ui.Image image = await picture.toImage(320 * ratio, 280 * ratio);
  final ByteData bytes = (await image.toByteData(
    format: ui.ImageByteFormat.rawRgba,
  ))!;
  image.dispose();
  picture.dispose();
  return bytes;
}

void main() {
  test('Reciprocal outlines preserve all paint and the default absence of a stroke', () async {
    for (final Size size in <Size>[const Size(48, 28), const Size(26, 44)]) {
      for (final int ratio in <int>[1, 2]) {
        final ByteData forward = await capture(false, size, ratio);
        final ByteData reverse = await capture(true, size, ratio);
        expect(forward.lengthInBytes, reverse.lengthInBytes);
        for (int i = 0; i < forward.lengthInBytes; i += 4) {
          final int pixel = forward.getUint32(i);
          if (pixel != reverse.getUint32(i) ||
              pixel >> 24 != 255 ||
              ((pixel >> 16) & 255) != ((pixel >> 8) & 255) ||
              (pixel & 255) != 255) {
            fail('Unexpected paint at ${i ~/ 4} for $size at ${ratio}x');
          }
        }
        for (int row = 0; row < 5; row += 1) {
          for (int col = 0; col < 5; col += 1) {
            int pixel(int x, int y) =>
                forward.getUint32(4 * (y * 320 * ratio + x));
            expect(
              pixel((64 * col + 32) * ratio, (56 * row + 28) * ratio),
              0xff0000ff,
            );
            expect(pixel(64 * col * ratio, 56 * row * ratio), 0xffffffff);
          }
        }
      }
    }
  });
}
