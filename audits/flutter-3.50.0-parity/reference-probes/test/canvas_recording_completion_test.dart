import 'dart:typed_data';
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('an extra restore keeps the initial frame and its live transform', () {
    final recorder = PictureRecorder();
    final canvas = Canvas(recorder)..translate(3, 5);
    final before = canvas.getTransform();
    canvas.restore();
    canvas.restore();
    expect(canvas.getSaveCount(), 1);
    expect(canvas.getTransform(), orderedEquals(before));
    recorder.endRecording().dispose();
  });

  test(
    'ending a recording restores every open clip, transform and opacity layer',
    () async {
      Future<ByteData> draw(bool explicit) async {
        final recorder = PictureRecorder();
        final canvas = Canvas(recorder)..translate(2, 0);
        canvas.saveLayer(
          const Rect.fromLTRB(0, 0, 8, 8),
          Paint()..color = const Color(0x80000000),
        );
        canvas.save();
        canvas.translate(1, 1);
        canvas.clipRect(const Rect.fromLTRB(1, 1, 3, 3), doAntiAlias: false);
        canvas.drawColor(const Color(0xffff0000), BlendMode.src);
        if (explicit) {
          canvas.restoreToCount(1);
        }
        final picture = recorder.endRecording();
        final image = picture.toImageSync(12, 12);
        try {
          return (await image.toByteData(format: ImageByteFormat.rawRgba))!;
        } finally {
          image.dispose();
          picture.dispose();
        }
      }

      final implicit = await draw(false);
      final explicit = await draw(true);
      expect(
        implicit.buffer.asUint8List(),
        orderedEquals(explicit.buffer.asUint8List()),
      );
      expect(implicit.getUint32((2 * 12 + 4) * 4), 0x80000080);
      expect(implicit.getUint32((2 * 12 + 3) * 4), 0);
    },
  );
}
