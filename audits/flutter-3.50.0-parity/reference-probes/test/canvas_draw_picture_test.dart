import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'a reused picture draws into each owning clip without an implicit layer',
    () async {
      const red = ui.Color(0xffcc2200);
      const blue = ui.Color(0xff003366);
      const green = ui.Color(0xff229944);
      final detail = ui.PictureRecorder();
      final inner = ui.Canvas(detail)
        ..save()
        ..clipRect(const ui.Rect.fromLTWH(1, 1, 4, 4), doAntiAlias: false)
        ..drawColor(const ui.Color(0), ui.BlendMode.clear)
        ..restore()
        ..drawRect(const ui.Rect.fromLTWH(0, 0, 2, 2), ui.Paint()..color = red);
      expect(inner.getSaveCount(), 1);
      final reusable = detail.endRecording();

      final parent = ui.PictureRecorder();
      final outer = ui.Canvas(parent)
        ..drawColor(blue, ui.BlendMode.src)
        ..save()
        ..clipRect(const ui.Rect.fromLTRB(3, 2, 15, 11), doAntiAlias: false)
        ..translate(4, 2)
        ..drawPicture(reusable)
        ..translate(6, 4)
        ..drawPicture(reusable)
        ..restore()
        ..drawRect(
          const ui.Rect.fromLTWH(1, 1, 1, 1),
          ui.Paint()..color = green,
        );
      expect(outer.getSaveCount(), 1);
      final picture = parent.endRecording();
      reusable.dispose();
      final image = await picture.toImage(16, 12);
      final rgba = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
          .buffer
          .asUint8List();
      for (var y = 0; y < 12; y++) {
        for (var x = 0; x < 16; x++) {
          var expected = [0, 51, 102, 255];
          if (x >= 3 && x < 15 && y >= 2 && y < 11) {
            for (final (dx, dy) in [(4, 2), (10, 6)]) {
              final localX = x - dx;
              final localY = y - dy;
              if (localX >= 1 && localX < 5 && localY >= 1 && localY < 5) {
                expected = [0, 0, 0, 0];
              }
              if (localX >= 0 && localX < 2 && localY >= 0 && localY < 2) {
                expected = [204, 34, 0, 255];
              }
            }
          }
          if (x == 1 && y == 1) {
            expected = [34, 153, 68, 255];
          }
          final i = 4 * (y * 16 + x);
          expect(rgba.sublist(i, i + 4), expected, reason: '($x,$y)');
        }
      }
      image.dispose();
      picture.dispose();
    },
  );
}
