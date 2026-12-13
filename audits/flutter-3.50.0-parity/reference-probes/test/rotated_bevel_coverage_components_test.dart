// Separate surface and child coverage from compositing on a white backdrop.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const int extent = 192;
const red = ui.Color(0xffff0000);
const white = ui.Color(0xffffffff);
const square = ui.Rect.fromLTWH(-50, -50, 100, 100);
const points = <ui.Offset>[
  ui.Offset(-30, -50),
  ui.Offset(30, -50),
  ui.Offset(50, -30),
  ui.Offset(50, 30),
  ui.Offset(30, 50),
  ui.Offset(-30, 50),
  ui.Offset(-50, 30),
  ui.Offset(-50, -30),
];

void main() {
  testWidgets('Isolate rotated bevel surface and child coverage', (
    tester,
  ) async {
    final directory = Platform.environment['INCULAR_BEVEL_COMPONENT_CAPTURE'];
    if (directory == null) fail('Set INCULAR_BEVEL_COMPONENT_CAPTURE');
    await tester.runAsync(() async {
      final bevel = ui.Path()..addPolygon(points, true);
      for (final mode in ['none', 'hard', 'aa', 'saved']) {
        for (final component in ['surface', 'child', 'stack']) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
          if (component == 'stack') canvas.drawColor(white, ui.BlendMode.src);
          canvas.translate(96, 96);
          canvas.rotate(1);
          final surface = component != 'child';
          final child = component != 'surface';
          final paint = ui.Paint();
          if (surface && mode != 'saved') {
            canvas.drawPath(bevel, paint..color = red);
          }
          if (mode != 'none') {
            canvas.clipPath(bevel, doAntiAlias: mode != 'hard');
          }
          if (mode == 'saved') {
            canvas.saveLayer(square, ui.Paint());
            if (surface) canvas.drawPaint(paint..color = red);
          }
          if (child) canvas.drawRect(square, paint..color = white);
          if (mode == 'saved') canvas.restore();
          final picture = recorder.endRecording();
          final image = await picture.toImage(extent, extent);
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          expect(data.lengthInBytes, extent * extent * 4);
          expect(
            data.getUint32(4 * (96 * extent + 96)),
            child ? 0xffffffff : 0xff0000ff,
          );
          expect(data.getUint32(0), component == 'stack' ? 0xffffffff : 0);
          File('$directory/flutter.$mode.$component.rgba').writeAsBytesSync(
            data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
          );
          image.dispose();
          picture.dispose();
        }
      }
    });
  });

  testWidgets('Compare hard masks to the unmasked child at the same pixels', (
    tester,
  ) async {
    final directory = Platform.environment['INCULAR_BEVEL_COMPONENT_CAPTURE'];
    if (directory == null) fail('Set INCULAR_BEVEL_COMPONENT_CAPTURE');
    await tester.runAsync(() async {
      final bevel = ui.Path()..addPolygon(points, true);
      final enclosing = ui.Path()
        ..addPolygon(
          points.map((p) => ui.Offset(p.dx * 1.65, p.dy * 1.65)).toList(),
          true,
        );
      Future<List<int>> capture(String kind, {bool mask = false}) async {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        if (kind == 'scissor') {
          canvas.clipRect(
            const ui.Rect.fromLTWH(0, 0, 98, 192),
            doAntiAlias: false,
          );
        }
        canvas.translate(96, 96);
        canvas.rotate(1);
        if (kind == 'bevel' || kind == 'enclosing') {
          canvas.clipPath(
            kind == 'bevel' ? bevel : enclosing,
            doAntiAlias: false,
          );
        }
        final paint = ui.Paint()..color = white;
        if (mask) {
          canvas.drawPaint(paint);
        } else {
          canvas.drawRect(square, paint);
        }
        final picture = recorder.endRecording();
        final image = await picture.toImage(extent, extent);
        try {
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          final bytes = data.buffer.asUint8List(
            data.offsetInBytes,
            data.lengthInBytes,
          );
          File('$directory/flutter.hard-$kind.${mask ? 'mask' : 'child'}.rgba')
              .writeAsBytesSync(bytes);
          return [for (var i = 3; i < bytes.length; i += 4) bytes[i]];
        } finally {
          image.dispose();
          picture.dispose();
        }
      }

      final child = await capture('none');
      final results = <String, int>{};
      for (final kind in ['bevel', 'enclosing', 'scissor']) {
        final mask = await capture(kind, mask: true);
        final maskedChild = await capture(kind);
        expect(mask, everyElement(anyOf(0, 255)), reason: kind);
        var changed = 0;
        for (var i = 0; i < child.length; i++) {
          if (mask[i] == 0) {
            expect(maskedChild[i], 0, reason: '$kind rejected pixel $i');
          } else if (maskedChild[i] != child[i]) {
            changed++;
          }
        }
        results[kind] = changed;
      }
      expect(results, {'bevel': 115, 'enclosing': 0, 'scissor': 121});
    });
  });
}
