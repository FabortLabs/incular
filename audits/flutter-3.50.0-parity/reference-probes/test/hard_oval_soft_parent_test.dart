import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const side = 96;
const parent = ui.Rect.fromLTRB(15.25, 17.5, 64.75, 55.25);
const ovalBounds = ui.Rect.fromLTWH(0, 0, 60, 60);

Future<ByteData> frame(int mode) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  if (mode != 2) {
    canvas.clipRect(parent);
  } else {
    canvas.clipRect(const ui.Rect.fromLTRB(15, 17, 65, 56), doAntiAlias: false);
  }
  if (mode != 0) {
    canvas.transform(
      Float64List.fromList([
        0.5403023,
        0.841471,
        0,
        0,
        -0.841471,
        0.5403023,
        0,
        0,
        0,
        0,
        1,
        0,
        40.25,
        3.5,
        0,
        1,
      ]),
    );
    canvas.clipPath(ui.Path()..addOval(ovalBounds), doAntiAlias: false);
  }
  canvas.drawPaint(ui.Paint()..color = const ui.Color(0xff00ff00));
  final picture = recorder.endRecording();
  final image = await picture.toImage(side, side);
  try {
    return (await image.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    ))!;
  } finally {
    image.dispose();
    picture.dispose();
  }
}

void main() {
  testWidgets('A hard rotated oval retains the fractional parent mask', (
    tester,
  ) async {
    final images = (await tester.runAsync(
      () async => (await frame(0), await frame(1), await frame(2)),
    ))!;
    final (soft, combined, hard) = images;
    final alpha = <int>[];
    var fractional = 0;
    for (var i = 0; i < side * side; ++i) {
      final a = combined.getUint8(4 * i + 3);
      final h = hard.getUint8(4 * i + 3);
      expect(h, anyOf(0, 255));
      expect(a, h == 0 ? 0 : soft.getUint8(4 * i + 3), reason: 'pixel $i');
      if (a > 0 && a < 255) fractional++;
      alpha.add(a);
    }
    expect(fractional, greaterThan(30));
    final output = Platform.environment['INCULAR_HARD_OVAL_SOFT_PARENT_OUTPUT'];
    if (output != null) File(output).writeAsBytesSync(alpha);
  });
}
