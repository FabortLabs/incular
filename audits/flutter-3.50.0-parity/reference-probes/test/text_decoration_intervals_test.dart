import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('decoration thickness changes stroke width, not dash intervals', () async {
    for (final thickness in [0.0, 1.0, 4.0]) {
      final paragraph = TextPainter(
        text: TextSpan(
          text: 'MMMMMMMM',
          style: TextStyle(
            fontSize: 14,
            color: const ui.Color(0xff000000),
            decoration: TextDecoration.overline,
            decorationStyle: TextDecorationStyle.dashed,
            decorationColor: const ui.Color(0xff0000ff),
            decorationThickness: thickness,
          ),
        ),
        textDirection: ui.TextDirection.ltr,
      )..layout();
      final recorder = ui.PictureRecorder();
      paragraph.paint(ui.Canvas(recorder), const ui.Offset(2, 6));
      final picture = recorder.endRecording();
      final image = await picture.toImage(124, 30);
      final data = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
      bool hasBlue(int x) {
        for (var y = 4; y <= 8; y++) {
          if (data.getUint8((124 * y + x) * 4 + 2) > 0) {
            return true;
          }
        }
        return false;
      }

      expect(
        List.generate(12, (x) => hasBlue(x + 2)),
        [true, true, true, true, false, false, true, true, true, true, false, false],
        reason: 'thickness $thickness',
      );
      image.dispose();
      picture.dispose();
      paragraph.dispose();
    }
  });
}
