import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'restore rolls back every transform and clip since its corresponding save',
    () async {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      expect(canvas.getSaveCount(), 1);
      canvas.translate(2, 1);
      expect(canvas.getSaveCount(), 1);

      canvas.save();
      canvas.translate(2, 1);
      canvas.clipRect(const ui.Rect.fromLTWH(0, 0, 8, 6), doAntiAlias: false);
      expect(canvas.getSaveCount(), 2);
      canvas.save();
      canvas.translate(2, 1);
      // This clip cuts a corner out of the draw. Restoring this frame must
      // remove it as well as the translation, but preserve the outer clip.
      canvas.clipRect(
        const ui.Rect.fromLTWH(-1, -1, 2, 2),
        clipOp: ui.ClipOp.difference,
        doAntiAlias: false,
      );
      canvas.drawRect(
        const ui.Rect.fromLTWH(0, 0, 4, 3),
        ui.Paint()..color = const ui.Color(0xffcc2200),
      );
      expect(canvas.getSaveCount(), 3);

      canvas.restore();
      expect(canvas.getSaveCount(), 2);
      canvas.restoreToCount(80);
      expect(canvas.getSaveCount(), 2);
      canvas.drawRect(
        const ui.Rect.fromLTWH(0, 0, 2, 2),
        ui.Paint()..color = const ui.Color(0xff229944),
      );
      canvas.restoreToCount(0);
      expect(canvas.getSaveCount(), 1);
      canvas.drawRect(
        const ui.Rect.fromLTWH(0, 0, 1, 1),
        ui.Paint()..color = const ui.Color(0xffffcc00),
      );

      final picture = recorder.endRecording();
      final image = await picture.toImage(16, 12);
      final rgba = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
          .buffer
          .asUint8List();
      for (var y = 0; y < 12; y++) {
        for (var x = 0; x < 16; x++) {
          final expected = switch ((x, y)) {
            (2, 1) => [255, 204, 0, 255],
            (>= 4 && < 6, >= 2 && < 4) => [34, 153, 68, 255],
            (>= 6 && < 10, >= 3 && < 6) when (x, y) != (6, 3) => [
              204,
              34,
              0,
              255,
            ],
            _ => [0, 0, 0, 0],
          };
          final i = 4 * (y * 16 + x);
          expect(rgba.sublist(i, i + 4), expected, reason: '($x,$y)');
        }
      }
      image.dispose();
      picture.dispose();
    },
  );

  test('restore to a saved transform composites the layer once and retires its clip', () async {
    final recorder = ui.PictureRecorder();
    final canvas = ui.Canvas(recorder)
      ..drawColor(const ui.Color(0xffffffff), ui.BlendMode.src)
      ..save()
      ..translate(2, 1)
      ..saveLayer(null, ui.Paint()..color = const ui.Color(0x80000000))
      ..clipRect(const ui.Rect.fromLTWH(0, 0, 4, 2), doAntiAlias: false)
      ..translate(1, 1)
      ..drawRect(
        const ui.Rect.fromLTWH(-2, -2, 8, 4),
        ui.Paint()..color = const ui.Color(0xffff0000),
      )
      ..drawRect(
        const ui.Rect.fromLTWH(0, 0, 1, 1),
        ui.Paint()..color = const ui.Color(0xff00ff00),
      );
    expect(canvas.getSaveCount(), 3);
    canvas.restoreToCount(2);
    canvas
      ..drawRect(
        const ui.Rect.fromLTWH(0, 0, 1, 1),
        ui.Paint()..color = const ui.Color(0xff0000ff),
      )
      ..drawRect(
        const ui.Rect.fromLTWH(5, 0, 1, 1),
        ui.Paint()..color = const ui.Color(0xff000000),
      );
    canvas.restoreToCount(1);
    expect(canvas.getSaveCount(), 1);
    final picture = recorder.endRecording();
    final image = await picture.toImage(16, 12);
    final rgba = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
        .buffer
        .asUint8List();
    for (var y = 0; y < 12; y++) {
      for (var x = 0; x < 16; x++) {
        final expected = switch ((x, y)) {
          (2, 1) => [0, 0, 255, 255],
          (7, 1) => [0, 0, 0, 255],
            (3, 2) => [126, 255, 126, 255],
            (>= 2 && < 6, >= 1 && < 3) => [255, 126, 126, 255],
          _ => [255, 255, 255, 255],
        };
        final i = 4 * (y * 16 + x);
        expect(rgba.sublist(i, i + 4), expected, reason: '($x,$y)');
      }
    }
    image.dispose();
    picture.dispose();
  });
}
