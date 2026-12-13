import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'Canvas rounds destination clip outward before mapping to local space',
    () {
      final recorder = PictureRecorder();
      final canvas = Canvas(recorder, const Rect.fromLTRB(0, 0, 100, 100));
      expect(
        canvas.getDestinationClipBounds(),
        const Rect.fromLTRB(0, 0, 100, 100),
      );
      canvas.save();
      canvas.translate(10.25, 20.75);
      canvas.scale(2, 4);
      canvas.clipRect(const Rect.fromLTRB(1.5, 2, 8.25, 9.5));
      expect(
        canvas.getDestinationClipBounds(),
        const Rect.fromLTRB(13, 28, 27, 59),
      );
      expect(
        canvas.getLocalClipBounds(),
        const Rect.fromLTRB(1.375, 1.8125, 8.375, 9.5625),
      );
      canvas.saveLayer(const Rect.fromLTRB(2, 3, 3, 4), Paint());
      expect(
        canvas.getDestinationClipBounds(),
        const Rect.fromLTRB(14.25, 32.75, 16.25, 36.75),
      );
      canvas.restoreToCount(1);
      expect(
        canvas.getDestinationClipBounds(),
        const Rect.fromLTRB(0, 0, 100, 100),
      );
      expect(canvas.getLocalClipBounds(), const Rect.fromLTRB(0, 0, 100, 100));
      recorder.endRecording().dispose();
    },
  );

  test('Canvas clip estimates retain holes and can remove a covered strip', () {
    final recorder = PictureRecorder();
    final canvas = Canvas(recorder, const Rect.fromLTRB(0, 0, 20, 20));
    canvas.clipRect(
      const Rect.fromLTRB(3, 3, 10, 10),
      clipOp: ClipOp.difference,
      doAntiAlias: false,
    );
    expect(
      canvas.getDestinationClipBounds(),
      const Rect.fromLTRB(0, 0, 20, 20),
    );
    canvas.clipRect(
      const Rect.fromLTRB(0, 0, 5, 20),
      clipOp: ClipOp.difference,
      doAntiAlias: false,
    );
    expect(
      canvas.getDestinationClipBounds(),
      const Rect.fromLTRB(5, 0, 20, 20),
    );
    canvas.clipRect(
      const Rect.fromLTRB(0, 0, 20, 20),
      clipOp: ClipOp.difference,
      doAntiAlias: false,
    );
    expect(canvas.getDestinationClipBounds(), Rect.zero);
    expect(canvas.getLocalClipBounds(), Rect.zero);
    recorder.endRecording().dispose();
  });

  test(
    'non-rectangular clips use conservative bounds and singular local mapping',
    () {
      final recorder = PictureRecorder();
      final canvas = Canvas(recorder);
      expect(canvas.getDestinationClipBounds(), Rect.largest);
      final first = Path()
        ..addRect(const Rect.fromLTRB(10, 10, 20, 20))
        ..addRect(const Rect.fromLTRB(80, 80, 100, 100));
      final second = Path()
        ..addRect(const Rect.fromLTRB(80, 10, 100, 20))
        ..addRect(const Rect.fromLTRB(10, 80, 20, 100));
      canvas.clipPath(first);
      canvas.clipPath(second);
      expect(
        canvas.getDestinationClipBounds(),
        const Rect.fromLTRB(10, 10, 100, 100),
      );
      canvas.scale(0, 1);
      expect(
        canvas.getDestinationClipBounds(),
        const Rect.fromLTRB(10, 10, 100, 100),
      );
      expect(canvas.getLocalClipBounds(), Rect.zero);
      recorder.endRecording().dispose();
    },
  );
  test('hard clips retain fractional destination bounds', () {
    final recorder = PictureRecorder();
    final canvas = Canvas(recorder, const Rect.fromLTRB(0.5, 0.5, 50.5, 50.5));
    expect(
      canvas.getDestinationClipBounds(),
      const Rect.fromLTRB(0.5, 0.5, 50.5, 50.5),
    );
    canvas.clipRect(
      const Rect.fromLTRB(1.25, 2.75, 10.5, 20.25),
      doAntiAlias: false,
    );
    expect(
      canvas.getDestinationClipBounds(),
      const Rect.fromLTRB(1.25, 2.75, 10.5, 20.25),
    );
    expect(
      canvas.getLocalClipBounds(),
      const Rect.fromLTRB(1.25, 2.75, 10.5, 20.25),
    );
    recorder.endRecording().dispose();
  });
  test('antialiased subtraction queries fractional strip edges', () async {
    for (final (edge, expectedBound) in [(5.25, 5.0), (5.75, 6.0)]) {
      final recorder = PictureRecorder();
      final canvas = Canvas(recorder, const Rect.fromLTRB(0, 0, 20, 20));
      canvas.clipRect(
        Rect.fromLTRB(-2, -2, edge, 22),
        clipOp: ClipOp.difference,
      );
      expect(
        canvas.getDestinationClipBounds(),
        Rect.fromLTRB(expectedBound, 0, 20, 20),
      );
      canvas.drawColor(const Color(0xffffffff), BlendMode.src);
      final picture = recorder.endRecording();
      final image = picture.toImageSync(20, 20);
      try {
        final bytes = (await image.toByteData(
          format: ImageByteFormat.rawRgba,
        ))!;
        expect(bytes.getUint8((10 * 20 + 5) * 4 + 3), edge < 5.5 ? 191 : 64);
      } finally {
        image.dispose();
        picture.dispose();
      }
    }
  });
}
