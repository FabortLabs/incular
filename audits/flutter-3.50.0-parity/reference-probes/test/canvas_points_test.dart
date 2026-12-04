import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const points = [
  ui.Offset(10, 10),
  ui.Offset(30, 10),
  ui.Offset(30, 30),
  ui.Offset(10, 30),
  ui.Offset(50, 30),
];

Future<Uint8List> read(
  ui.PointMode mode,
  ui.StrokeCap cap,
  double width,
  List<ui.Offset> points, [
  int scale = 1,
]) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)..scale(scale.toDouble());
  canvas.drawPoints(
    mode,
    points,
    ui.Paint()
      ..color = const ui.Color(0x60ffffff)
      ..strokeWidth = width
      ..strokeCap = cap,
  );
  final picture = recorder.endRecording();
  final image = await picture.toImage(60 * scale, 42 * scale);
  final bytes = (await image.toByteData())!.buffer.asUint8List();
  image.dispose();
  picture.dispose();
  return bytes;
}

int alpha(Uint8List image, int x, int y) => image[(y * 60 + x) * 4 + 3];

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('Canvas point modes use independent segments and point caps', () async {
    const butt = ui.StrokeCap.butt;
    const square = ui.StrokeCap.square;
    const round = ui.StrokeCap.round;
    final endpoints = await read(ui.PointMode.lines, butt, 6, points);
    final polygon = await read(ui.PointMode.polygon, butt, 6, points);
    for (final (x, y, pairAlpha, polygonAlpha) in [
      (20, 10, 96, 96),
      (30, 20, 0, 96),
      (20, 30, 96, 156),
      (40, 30, 0, 96),
      (50, 30, 0, 0),
      (10, 20, 0, 0),
      (29, 10, 96, 156),
    ]) {
      expect(alpha(endpoints, x, y), pairAlpha);
      expect(alpha(polygon, x, y), polygonAlpha);
    }
    final squarePoints = await read(ui.PointMode.points, square, 6, points);
    final buttPoints = await read(ui.PointMode.points, butt, 6, points);
    final roundPoints = await read(ui.PointMode.points, round, 6, points);
    expect(squarePoints, orderedEquals(buttPoints));
    expect(alpha(squarePoints, 7, 7), 96);
    expect(alpha(roundPoints, 10, 10), 96);
    expect(alpha(roundPoints, 7, 7), lessThan(32));
    expect(alpha(roundPoints, 20, 10), 0);
    final same = [points.first, points.first];
    final noCap = await read(ui.PointMode.lines, butt, 6, same);
    expect(noCap.every((byte) => byte == 0), isTrue);
    for (final cap in [square, round]) {
      expect(alpha(await read(ui.PointMode.lines, cap, 6, same), 10, 10), 96);
    }
    final hairline = await read(ui.PointMode.points, butt, 0, points);
    for (final (x, y, expected) in [
      (9, 9, 24),
      (10, 9, 24),
      (10, 10, 24),
      (10, 8, 0),
      (20, 10, 0),
    ]) {
      expect(alpha(hairline, x, y), expected);
    }

    final doubled = await read(ui.PointMode.points, butt, 0, [points.first], 2);
    for (final (x, y, expected) in [
      (19, 19, 24),
      (20, 19, 24),
      (19, 20, 24),
      (20, 20, 24),
      (20, 18, 0),
    ]) {
      expect(doubled[(y * 120 + x) * 4 + 3], expected);
    }
    final aligned = await read(ui.PointMode.points, butt, 0, [
      const ui.Offset(10.5, 10.5),
    ]);
    expect(alpha(aligned, 10, 10), 96);
    expect(
      [
        for (var i = 3; i < aligned.length; i += 4)
          if (aligned[i] != 0) aligned[i],
      ],
      [96],
    );
    const phase = ui.Offset(10.25, 10.25);
    final squarePhase = await read(ui.PointMode.points, square, 0, [phase]);
    for (final cap in [butt, round, square]) {
      expect(
        await read(ui.PointMode.points, cap, 0, [phase]),
        orderedEquals(squarePhase),
      );
      for (final mode in [ui.PointMode.lines, ui.PointMode.polygon]) {
        expect(
          (await read(mode, cap, 0, [phase, phase])).every((byte) => byte == 0),
          isTrue,
        );
      }
    }
    for (final (x, y, expected) in [
      (9, 9, 6),
      (10, 9, 18),
      (9, 10, 18),
      (10, 10, 54),
      (10, 11, 0),
    ]) {
      expect(alpha(squarePhase, x, y), expected);
    }
  });
}
