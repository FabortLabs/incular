import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<List<int>> sample(
  ui.Color backdrop, {
  required bool clip,
  required bool translate,
  required int secondDraw,
}) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)
    ..drawColor(backdrop, ui.BlendMode.src)
    ..saveLayer(null, ui.Paint()..color = const ui.Color(0x80000000));
  if (clip) {
    canvas.clipRect(const ui.Rect.fromLTWH(1, 1, 7, 6), doAntiAlias: false);
  }
  if (translate) {
    canvas.translate(2, 2);
  }
  canvas.drawRect(
    const ui.Rect.fromLTWH(0, 0, 4, 4),
    ui.Paint()..color = const ui.Color(0xffff0000),
  );
  if (secondDraw != 0) {
    canvas.drawRect(
      ui.Rect.fromLTWH(secondDraw == 1 ? 4 : 2, 2, 1, 1),
      ui.Paint()..color = const ui.Color(0xff00ff00),
    );
  }
  canvas.restore();
  final picture = recorder.endRecording();
  final image = await picture.toImage(8, 8);
  final rgba = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
      .buffer
      .asUint8List();
  final result = rgba.sublist(4 * (3 * 8 + 3), 4 * (3 * 8 + 3) + 4);
  image.dispose();
  picture.dispose();
  return result;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('Overlapping draws change pinned layer rounding, independent of clip and transform', () async {
    for (final (name, backdrop, distributed, overlapping) in [
      (
        'white',
        const ui.Color(0xffffffff),
        [255, 127, 127, 255],
        [255, 126, 126, 255],
      ),
      (
        'blue',
        const ui.Color(0xff0000ff),
        [128, 0, 127, 255],
        [128, 0, 126, 255],
      ),
      (
        'gray',
        const ui.Color(0xff808080),
        [192, 64, 64, 255],
        [191, 63, 63, 255],
      ),
      ('clear', const ui.Color(0), [128, 0, 0, 128], [128, 0, 0, 128]),
    ]) {
      for (var secondDraw = 0; secondDraw < 3; secondDraw++) {
        final actual = <List<int>>[];
        for (final (clip, translate) in [
          (false, false),
          (true, false),
          (false, true),
          (true, true),
        ]) {
          actual.add(
            await sample(
              backdrop,
              clip: clip,
              translate: translate,
              secondDraw: secondDraw,
            ),
          );
        }
        expect(
          actual,
          List.filled(4, secondDraw == 2 ? overlapping : distributed),
          reason: '$name, second draw $secondDraw',
        );
      }
    }
  });
}
