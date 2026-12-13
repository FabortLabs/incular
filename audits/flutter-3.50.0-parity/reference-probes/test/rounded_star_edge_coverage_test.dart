import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('rounded star tip coverage around the physical viewport edge', (
    tester,
  ) async {
    final key = GlobalKey();
    for (final (offset, reference, centerReference) in [
      (0.0, [238, 241, 245, 255, 255, 255], [255, 255, 255, 255]),
      (1.0 / 12.0, [173, 176, 180, 183, 187, 191], [191, 255, 255, 255]),
      (1.0 / 6.0, [109, 112, 116, 119, 123, 127], [127, 255, 255, 255]),
      (2.0 / 3.0, [0, 0, 0, 0, 0, 0], [0, 0, 255, 255]),
    ]) {
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: Transform.translate(
            offset: Offset(0, offset),
            child: const DecoratedBox(
              decoration: ShapeDecoration(
                color: Color(0xff000000),
                shape: StarBorder(pointRounding: 1.0),
              ),
              child: SizedBox.expand(),
            ),
          ),
        ),
      );
      final render = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      await tester.runAsync(() async {
        final frame = await render.toImage(pixelRatio: 3);
        try {
          final data = (await frame.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          ))!;
          int alpha(int x, int y) =>
              data.getUint8((y * frame.width + x) * 4 + 3);
          final row = [for (int x = 1194; x < 1206; x++) alpha(x, 0)];
          final center = [for (int y = 0; y < 4; y++) alpha(1200, y)];
          expect(frame.width, 2400);
          expect(frame.height, 1800);
          expect(row, [
            ...reference,
            ...reference.reversed,
          ], reason: 'offset $offset');
          expect(center, centerReference, reason: 'offset $offset');
        } finally {
          frame.dispose();
        }
      });
    }
  });
  test(
    'rounded star tip with a surface edge, hard clip, and interior row',
    () async {
      final path = const StarBorder(pointRounding: 1)
          .getOuterPath(const Rect.fromLTWH(0, 0, 800, 600));
      for (final shift in [0, 6, 30]) {
        for (final hardClip in [false, true]) {
          final recorder = ui.PictureRecorder();
          final canvas = Canvas(recorder);
          if (hardClip) {
            canvas.clipRect(
              Rect.fromLTWH(0, shift.toDouble(), 2400, 1800),
              doAntiAlias: false,
            );
          }
          canvas.translate(0, shift.toDouble());
          canvas.scale(3);
          canvas.drawPath(path, Paint()..color = const Color(0xff000000));
          final picture = recorder.endRecording();
          final frame = await picture.toImage(2400, 1800 + shift);
          try {
            final data = (await frame.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            ))!;
            int alpha(int x, int y) =>
                data.getUint8((y * frame.width + x) * 4 + 3);
            final row = [for (var x = 1189; x < 1211; x++) alpha(x, shift)];
            if (hardClip && shift > 0) {
              expect(
                [for (var x = 1189; x < 1211; x++) alpha(x, shift - 1)],
                List.filled(22, 0),
                reason: 'hard clip at $shift',
              );
            }
            final left = shift == 0 || hardClip
                ? [219, 223, 227, 230, 234, 238, 241, 245, 255, 255, 255]
                : [218, 222, 226, 229, 233, 237, 240, 244, 247, 255, 255];
            expect(row, [
              ...left,
              ...left.reversed,
            ], reason: 'shift $shift, hard clip $hardClip');
          } finally {
            frame.dispose();
            picture.dispose();
          }
        }
      }
    },
  );
}
