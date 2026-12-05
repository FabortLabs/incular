import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<List<int>> render(
  void Function(ui.Canvas) paint, {
  ui.Rect? hint,
}) async {
  final recorder = ui.PictureRecorder();
  final canvas = hint == null ? ui.Canvas(recorder) : ui.Canvas(recorder, hint);
  paint(canvas);
  final picture = recorder.endRecording();
  final image = await picture.toImage(16, 12);
  final rgba = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
      .buffer
      .asUint8List()
      .toList();
  image.dispose();
  picture.dispose();
  return rgba;
}

void expectFrame(List<int> rgba, List<int> Function(int, int) expected) {
  for (var y = 0; y < 12; y++) {
    for (var x = 0; x < 16; x++) {
      final offset = 4 * (y * 16 + x);
      expect(
        rgba.sublist(offset, offset + 4),
        expected(x, y),
        reason: '($x,$y)',
      );
    }
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const blue = ui.Color(0xff003366);
  const red = ui.Color(0xffcc2200);
  const green = ui.Color(0xff229944);
  const blueBytes = [0, 51, 102, 255];
  const redBytes = [204, 34, 0, 255];
  const greenBytes = [34, 153, 68, 255];
  const transparent = [0, 0, 0, 0];

  test(
    'drawColor fills the target, including beyond a recording hint',
    () async {
      final rgba = await render(
        (canvas) => canvas.drawColor(blue, ui.BlendMode.src),
        hint: const ui.Rect.fromLTWH(4, 3, 8, 6),
      );
      expectFrame(rgba, (_, _) => blueBytes);
    },
  );

  test(
    'drawColor follows the established clip but not a later transform',
    () async {
      final rgba = await render((canvas) {
        canvas.drawColor(blue, ui.BlendMode.src);
        canvas.save();
        canvas.translate(3, 2);
        canvas.clipRect(const ui.Rect.fromLTWH(1, 1, 8, 6), doAntiAlias: false);
        canvas.translate(999, 999);
        canvas.drawColor(red, ui.BlendMode.src);
        canvas.restore();
        canvas.drawRect(
          const ui.Rect.fromLTWH(14, 10, 2, 2),
          ui.Paint()..color = green,
        );
      });
      expectFrame(
        rgba,
        (x, y) => (x >= 14 && y >= 10)
            ? greenBytes
            : (x >= 4 && x < 12 && y >= 3 && y < 9)
            ? redBytes
            : blueBytes,
      );
    },
  );

  test(
    'transparent source replacement and Clear touch exactly the clip',
    () async {
      final rgba = await render((canvas) {
        canvas.drawColor(blue, ui.BlendMode.src);
        canvas.save();
        canvas.clipRect(const ui.Rect.fromLTWH(1, 1, 4, 3), doAntiAlias: false);
        canvas.drawColor(const ui.Color(0x00ff0000), ui.BlendMode.src);
        canvas.restore();
        canvas.save();
        canvas.clipRect(const ui.Rect.fromLTWH(8, 6, 4, 3), doAntiAlias: false);
        canvas.drawColor(red, ui.BlendMode.clear);
        canvas.restore();
      });
      expectFrame(
        rgba,
        (x, y) =>
            ((x >= 1 && x < 5 && y >= 1 && y < 4) ||
                (x >= 8 && x < 12 && y >= 6 && y < 9))
            ? transparent
            : blueBytes,
      );
    },
  );

  test(
    'Clear blends with the destination at the soft edge of a clip',
    () async {
      final rgba = await render((canvas) {
        canvas.drawColor(blue, ui.BlendMode.src);
        canvas.clipRect(const ui.Rect.fromLTRB(4.5, 0, 12, 12));
        canvas.drawColor(red, ui.BlendMode.clear);
      });
      expectFrame(
        rgba,
        (x, _) => x == 4
            ? [0, 25, 51, 127]
            : x >= 5 && x < 12
            ? transparent
            : blueBytes,
      );
    },
  );
}
