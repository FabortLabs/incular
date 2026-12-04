import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'The rotated logo overlap draws the same rectangle and path mask',
    (tester) async {
      final masks = await tester.runAsync(() async {
        const rect = ui.Rect.fromLTWH(59.8, 123.1, 39.4, 39.4);
        final result = <Uint8List>[];
        for (final path in [false, true]) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder)
            ..translate(100, 0)
            ..scale(600 / 202)
            ..translate(18, 0)
            ..transform(
              Float64List.fromList([
                0.7071,
                -0.7071,
                0,
                0,
                0.7071,
                0.7071,
                0,
                0,
                0,
                0,
                1,
                0,
                -77.697,
                98.057,
                0,
                1,
              ]),
            );
          final paint = ui.Paint()..color = const ui.Color(0xFF29B6F6);
          if (path) {
            canvas.drawPath(
              ui.Path()
                ..moveTo(rect.left, rect.top)
                ..lineTo(rect.right, rect.top)
                ..lineTo(rect.right, rect.bottom)
                ..lineTo(rect.left, rect.bottom)
                ..close(),
              paint,
            );
          } else {
            canvas.drawRect(rect, paint);
          }
          final picture = recorder.endRecording();
          try {
            final image = await picture.toImage(800, 600);
            try {
              final raw = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              result.add(
                Uint8List.fromList(
                  raw.buffer.asUint8List(raw.offsetInBytes, raw.lengthInBytes),
                ),
              );
            } finally {
              image.dispose();
            }
          } finally {
            picture.dispose();
          }
        }
        return result;
      });
      expect(masks, isNotNull);
      final rect = masks![0];
      final path = masks[1];
      int alpha(int x, int y) => rect[(y * 800 + x) * 4 + 3];
      expect(alpha(389, 360), 255);
      expect(alpha(369, 360), 0);
      for (final (y, left, right) in [
        (345, 385, 393),
        (360, 370, 408),
        (399, 331, 447),
      ]) {
        expect(alpha(left, y), 108);
        expect(alpha(right, y), 143);
      }
      final mismatch = [
        for (var i = 3; i < rect.length; i += 4)
          if (rect[i] != path[i]) i ~/ 4,
      ];
      expect(
        mismatch,
        isEmpty,
        reason: 'Flutters rotated rectangle uses the path coverage',
      );
      File('rotated-logo-overlap-rect.rgba').writeAsBytesSync(rect);
      File('rotated-logo-overlap-path.rgba').writeAsBytesSync(path);
    },
  );
}
