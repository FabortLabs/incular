import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> read(
  ui.RRect outer,
  ui.RRect inner,
  ui.PaintingStyle style, {
  ui.Color color = const ui.Color(0xffffffff),
}) async {
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder).drawDRRect(
    outer,
    inner,
    ui.Paint()
      ..color = color
      ..style = style
      ..strokeWidth = 3,
  );
  final picture = recorder.endRecording();
  final image = await picture.toImage(68, 56);
  final bytes = (await image.toByteData())!.buffer.asUint8List();
  image.dispose();
  picture.dispose();
  return bytes;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('rounded cutouts do not add a border when filled', () async {
    final outer = ui.RRect.fromLTRBR(
      8,
      8,
      56,
      48,
      const ui.Radius.circular(10),
    );
    final nested = ui.RRect.fromLTRBR(
      22,
      19,
      42,
      36,
      const ui.Radius.circular(4),
    );
    final touching = ui.RRect.fromLTRBR(
      22,
      19,
      56,
      36,
      const ui.Radius.circular(4),
    );
    final outside = ui.RRect.fromLTRBR(
      32,
      19,
      64,
      36,
      const ui.Radius.circular(4),
    );
    final corner = ui.RRect.fromLTRBR(8, 8, 13, 14, ui.Radius.zero);
    final empty = ui.RRect.fromLTRBR(18, 20, 18, 25, ui.Radius.zero);
    const fill = ui.PaintingStyle.fill;
    const stroke = ui.PaintingStyle.stroke;
    const noSamples = <(int, int)>[];
    for (final (label, inner, style, visible, clear) in [
      (
        'nested fill',
        nested,
        fill,
        [(10, 28), (44, 28), (50, 28)],
        [(24, 29), (33, 28), (59, 28), (8, 8)],
      ),
      (
        'nested stroke',
        nested,
        stroke,
        [(22, 28), (55, 28), (30, 8)],
        [(10, 28), (24, 29), (33, 28), (44, 28)],
      ),
      (
        'touching fill',
        touching,
        fill,
        [(14, 28), (18, 20)],
        [(33, 28), (50, 28), (55, 28)],
      ),
      (
        'touching stroke',
        touching,
        stroke,
        [(22, 28), (55, 28), (30, 8)],
        [(24, 29), (50, 28), (59, 28)],
      ),
      (
        'outside fill',
        outside,
        fill,
        noSamples,
        [(24, 29), (50, 28), (59, 28)],
      ),
      (
        'outside stroke',
        outside,
        stroke,
        noSamples,
        [(24, 29), (50, 28), (59, 28)],
      ),
      (
        'identical fill',
        outer,
        fill,
        noSamples,
        [(14, 28), (33, 28), (55, 28)],
      ),
      (
        'identical stroke',
        outer,
        stroke,
        [(55, 28), (30, 8)],
        [(14, 28), (33, 28)],
      ),
      ('corner toggle', corner, fill, [(9, 9), (16, 10)], [(12, 11), (55, 11)]),
      (
        'empty inner fill',
        empty,
        fill,
        [(22, 28), (33, 28), (50, 28)],
        [(8, 8), (59, 28)],
      ),
      (
        'empty inner stroke',
        empty,
        stroke,
        [(55, 28), (30, 8)],
        [(18, 23), (33, 28), (59, 28)],
      ),
    ]) {
      final bytes = await read(outer, inner, style);
      for (final (x, y) in visible) {
        expect(
          bytes[(y * 68 + x) * 4 + 3],
          greaterThanOrEqualTo(180),
          reason: '$label at $x,$y',
        );
      }
      for (final (x, y) in clear) {
        expect(
          bytes[(y * 68 + x) * 4 + 3],
          lessThanOrEqualTo(20),
          reason: '$label at $x,$y',
        );
      }
      if (visible.isEmpty) {
        expect(bytes.every((byte) => byte == 0), isTrue, reason: label);
      }
    }
  });
  test('coincident stroke edges apply a translucent paint once', () async {
    final outer = ui.RRect.fromLTRBR(
      8,
      8,
      56,
      48,
      const ui.Radius.circular(10),
    );
    final empty = ui.RRect.fromLTRBR(18, 20, 18, 25, ui.Radius.zero);
    final touching = ui.RRect.fromLTRBR(
      22,
      19,
      56,
      36,
      const ui.Radius.circular(4),
    );
    const paint = ui.Color(0x60ffffff);
    for (final inner in [empty, outer, touching]) {
      final bytes = await read(
        outer,
        inner,
        ui.PaintingStyle.stroke,
        color: paint,
      );
      expect(bytes[(28 * 68 + 55) * 4 + 3], 96);
    }
  });
}
