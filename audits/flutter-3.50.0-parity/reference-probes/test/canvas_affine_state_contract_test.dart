import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';

List<double> affine(Canvas canvas) {
  final m = canvas.getTransform();
  return [m[0], m[1], m[4], m[5], m[12], m[13]];
}

void expectAffine(Canvas canvas, List<double> expected) {
  final actual = affine(canvas);
  for (var i = 0; i < actual.length; i++) {
    expect(actual[i], closeTo(expected[i], 0.00001), reason: 'coefficient $i');
  }
}

void main() {
  test('Canvas composes scale, rotation and skew without adding a save', () {
    final recorder = PictureRecorder();
    final canvas = Canvas(recorder);
    expectAffine(canvas, [1, 0, 0, 1, 0, 0]);
    canvas.translate(10, 20);
    canvas.scale(2, 3);
    canvas.rotate(math.pi / 2);
    canvas.skew(0.25, -0.5);
    expectAffine(canvas, [1, 3, -2, 0.75, 10, 20]);
    expect(canvas.getSaveCount(), 1);
    recorder.endRecording().dispose();
  });

  test('Canvas restores the exact affine through clips, layers and replay', () {
    final childRecorder = PictureRecorder();
    final child = Canvas(childRecorder)..translate(700, 800);
    child.drawRect(const Rect.fromLTWH(0, 0, 1, 1), Paint());
    final picture = childRecorder.endRecording();
    final recorder = PictureRecorder();
    final canvas = Canvas(recorder);
    canvas.scale(-2);
    canvas.save();
    canvas.translate(30, 40);
    canvas.clipRect(const Rect.fromLTWH(0, 0, 100, 100));
    canvas.saveLayer(const Rect.fromLTWH(0, 0, 20, 20), Paint());
    canvas.scale(0, 3);
    expectAffine(canvas, [0, 0, 0, -6, -60, -80]);
    canvas.drawPicture(picture);
    expectAffine(canvas, [0, 0, 0, -6, -60, -80]);
    canvas.restore();
    expectAffine(canvas, [-2, 0, 0, -2, -60, -80]);
    canvas.restoreToCount(1);
    expectAffine(canvas, [-2, 0, 0, -2, 0, 0]);
    picture.dispose();
    recorder.endRecording().dispose();
  });
  test(
    'transform order paints at the queried coordinates and restore clears it',
    () async {
      final recorder = PictureRecorder();
      final canvas = Canvas(recorder)..save();
      canvas.translate(10, 20);
      canvas.scale(2, 3);
      canvas.rotate(math.pi / 2);
      canvas.skew(0.25, -0.5);
      canvas.drawRect(
        const Rect.fromLTWH(0, 0, 4, 4),
        Paint()..color = const Color(0xffff0000),
      );
      canvas.restore();
      canvas.drawRect(
        const Rect.fromLTWH(1, 1, 2, 2),
        Paint()..color = const Color(0xff00ff00),
      );
      final picture = recorder.endRecording();
      final image = picture.toImageSync(28, 38);
      try {
        final bytes = (await image.toByteData(
          format: ImageByteFormat.rawRgba,
        ))!;
        int pixel(int x, int y) => bytes.getUint32((y * 28 + x) * 4);
        expect(pixel(8, 26), 0xff0000ff);
        expect(pixel(1, 1), 0x00ff00ff);
        for (final (x, y) in [(17, 26), (8, 19), (0, 26)]) {
          expect(pixel(x, y), 0);
        }
      } finally {
        image.dispose();
        picture.dispose();
      }
    },
  );
}
