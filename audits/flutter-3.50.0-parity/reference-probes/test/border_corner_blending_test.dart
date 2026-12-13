import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const _background = ui.Color(0xff335577);
const _fill = ui.Color(0xffeaac8b);
const _black = ui.Color(0xff000000);
const _white = ui.Color(0xffffffff);

// Pinned straight ARGB pixels: outer corner and, at 2x, the next
// pixel on the same diagonal join. The separate stages isolate coverage
// from alpha compositing over the decoration's half-inset background.
const _pixels = <(int, String, String), (int, int?)>{
  (1, 'top-left', 'coverage-first'): (0x80000000, null),
  (1, 'top-left', 'coverage-second'): (0x80ffffff, null),
  (1, 'top-left', 'underlay'): (0xff616b7c, null),
  (1, 'top-left', 'first'): (0xff30353e, null),
  (1, 'top-left', 'both'): (0xff989a9f, null),
  (1, 'bottom-right', 'coverage-first'): (0x80ffffff, null),
  (1, 'bottom-right', 'coverage-second'): (0x80000000, null),
  (1, 'bottom-right', 'underlay'): (0xff616b7c, null),
  (1, 'bottom-right', 'first'): (0xffb0b5be, null),
  (1, 'bottom-right', 'both'): (0xff585a5f, null),
  (2, 'top-left', 'coverage-first'): (0x80000000, 0x80000000),
  (2, 'top-left', 'coverage-second'): (0x80ffffff, 0x80ffffff),
  (2, 'top-left', 'underlay'): (0xff335577, 0xffeaac8b),
  (2, 'top-left', 'first'): (0xff192a3b, 0xff755645),
  (2, 'top-left', 'both'): (0xff8c959d, 0xffbaaba2),
  (2, 'bottom-right', 'coverage-first'): (0x80ffffff, 0x80ffffff),
  (2, 'bottom-right', 'coverage-second'): (0x80000000, 0x80000000),
  (2, 'bottom-right', 'underlay'): (0xff335577, 0xffeaac8b),
  (2, 'bottom-right', 'first'): (0xff99aabb, 0xfff5d6c5),
  (2, 'bottom-right', 'both'): (0xff4c555d, 0xff7a6b62),
};

void main() {
  testWidgets(
    'samples each opaque border corner draw before and after blending',
    (WidgetTester tester) async {
      await tester.runAsync(() async {
        for (final ratio in [1, 2]) {
          for (final (name, points, blackFirst, sample) in [
            (
              'top-left',
              [
                [
                  const ui.Offset(20, 16),
                  const ui.Offset(100, 16),
                  const ui.Offset(99, 17),
                  const ui.Offset(21, 17),
                ],
                [
                  const ui.Offset(20, 64),
                  const ui.Offset(20, 16),
                  const ui.Offset(21, 17),
                  const ui.Offset(21, 63),
                ],
              ],
              true,
              (20, 16),
            ),
            (
              'bottom-right',
              [
                [
                  const ui.Offset(100, 16),
                  const ui.Offset(100, 64),
                  const ui.Offset(99, 63),
                  const ui.Offset(99, 17),
                ],
                [
                  const ui.Offset(100, 64),
                  const ui.Offset(20, 64),
                  const ui.Offset(21, 63),
                  const ui.Offset(99, 63),
                ],
              ],
              false,
              (99, 63),
            ),
          ]) {
            for (final stage in [
              'coverage-first',
              'coverage-second',
              'underlay',
              'first',
              'both',
            ]) {
              final recorder = ui.PictureRecorder();
              final canvas = ui.Canvas(recorder)..scale(ratio.toDouble());
              if (!stage.startsWith('coverage')) {
                canvas.drawRect(
                  const ui.Rect.fromLTWH(0, 0, 120, 80),
                  ui.Paint()..color = _background,
                );
                canvas.drawRect(
                  const ui.Rect.fromLTRB(20.5, 16.5, 99.5, 63.5),
                  ui.Paint()..color = _fill,
                );
              }
              if (stage == 'first' ||
                  stage == 'both' ||
                  stage == 'coverage-first') {
                canvas.drawPath(
                  ui.Path()..addPolygon(points.first, true),
                  ui.Paint()..color = blackFirst ? _black : _white,
                );
              }
              if (stage == 'both' || stage == 'coverage-second') {
                canvas.drawPath(
                  ui.Path()..addPolygon(points.last, true),
                  ui.Paint()..color = blackFirst ? _white : _black,
                );
              }
              final picture = recorder.endRecording();
              final image = await picture.toImage(120 * ratio, 80 * ratio);
              try {
                final bytes = (await image.toByteData(
                  format: ui.ImageByteFormat.rawStraightRgba,
                ))!;
                final x = name == 'top-left'
                    ? sample.$1 * ratio
                    : (sample.$1 + 1) * ratio - 1;
                final y = name == 'top-left'
                    ? sample.$2 * ratio
                    : (sample.$2 + 1) * ratio - 1;
                final offset = 4 * (y * image.width + x);
                int argb(int i) =>
                    bytes.getUint8(i + 3) << 24 |
                    bytes.getUint8(i) << 16 |
                    bytes.getUint8(i + 1) << 8 |
                    bytes.getUint8(i + 2);
                final innerOffset = name == 'top-left'
                    ? offset + 4 * (image.width + 1)
                    : offset - 4 * (image.width + 1);
                expect(
                  (argb(offset), ratio == 2 ? argb(innerOffset) : null),
                  _pixels[(ratio, name, stage)]!,
                  reason: '$ratio $name $stage',
                );
              } finally {
                image.dispose();
                picture.dispose();
              }
            }
          }
        }
      });
    },
  );
}
