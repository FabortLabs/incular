import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

typedef Draw = void Function(ui.Canvas canvas, ui.Paint paint);

Future<List<int>> mask(
  Draw draw, {
  bool? antialias,
  ui.BlendMode blend = ui.BlendMode.srcOver,
}) async {
  final recorder = ui.PictureRecorder();
  final paint = ui.Paint()
    ..color = const ui.Color(0xff139de1)
    ..blendMode = blend;
  if (antialias != null) {
    paint.isAntiAlias = antialias;
  }
  draw(ui.Canvas(recorder), paint);
  final picture = recorder.endRecording();
  final image = await picture.toImage(16, 16);
  try {
    final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
    return [for (var i = 0; i < 256; i++) bytes.getUint8(i * 4 + 3)];
  } finally {
    image.dispose();
    picture.dispose();
  }
}

void main() {
  const outer = ui.Rect.fromLTRB(1.25, 2.25, 9.25, 10.25);
  const hole = ui.Rect.fromLTRB(3.25, 4.25, 7.25, 8.25);
  final fill = ui.Path()
    ..fillType = ui.PathFillType.evenOdd
    ..addRect(outer)
    ..addRect(hole);

  test(
    'Canvas path defaults to AA and can draw a hard even-odd edge',
    () async {
      void draw(ui.Canvas canvas, ui.Paint paint) =>
          canvas.drawPath(fill, paint);
      final ordinary = await mask(draw);
      expect(ordinary, await mask(draw, antialias: true));
      expect(ordinary[2 * 16 + 1], isNot(anyOf(0, 255)));
      expect(ordinary[4 * 16 + 3], isNot(anyOf(0, 255)));
      final hard = await mask(draw, antialias: false);
      expect(hard, [
        for (var y = 0; y < 16; y++)
          for (var x = 0; x < 16; x++)
            outer.contains(ui.Offset(x + .5, y + .5)) &&
                    !hole.contains(ui.Offset(x + .5, y + .5))
                ? 255
                : 0,
      ]);
    },
  );

  test('Canvas line AA is independent of the stroke width', () async {
    void draw(ui.Canvas canvas, ui.Paint paint) {
      paint.strokeWidth = 2;
      canvas.drawLine(
        const ui.Offset(2.25, 5.25),
        const ui.Offset(10.25, 5.25),
        paint,
      );
    }

    final ordinary = await mask(draw);
    expect(ordinary[4 * 16 + 2], isNot(anyOf(0, 255)));
    final hard = await mask(draw, antialias: false);
    expect(hard, [
      for (var y = 0; y < 16; y++)
        for (var x = 0; x < 16; x++)
          x >= 2 && x < 10 && y >= 4 && y < 6 ? 255 : 0,
    ]);
  });
  test('hard vector coverage is unchanged by Src blending on clear', () async {
    for (final draw in <Draw>[
      (canvas, paint) => canvas.drawPath(fill, paint),
      (canvas, paint) => canvas.drawRect(outer, paint),
      (canvas, paint) {
        paint.strokeWidth = 2;
        canvas.drawLine(
          const ui.Offset(2.25, 5.25),
          const ui.Offset(10.25, 5.25),
          paint,
        );
      },
    ]) {
      expect(
        await mask(draw, antialias: false, blend: ui.BlendMode.src),
        await mask(draw, antialias: false),
      );
    }
    final hardRect = await mask(
      (canvas, paint) => canvas.drawRect(outer, paint),
      antialias: false,
    );
    expect(hardRect, [
      for (var y = 0; y < 16; y++)
        for (var x = 0; x < 16; x++)
          outer.contains(ui.Offset(x + .5, y + .5)) ? 255 : 0,
    ]);
  });
}
