// Diagnostic comparison for the embedded FlutterTest font at 42 device pixels.
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<(double, List<int>)> cover({
  required double pointSize,
  required double scale,
  required double physicalY,
}) async {
  final ui.ParagraphBuilder builder = ui.ParagraphBuilder(
    ui.ParagraphStyle(fontFamily: 'FlutterTest', fontSize: pointSize),
  );
  builder.pushStyle(ui.TextStyle(color: const ui.Color(0xff000000)));
  builder.addText('a');
  final ui.Paragraph paragraph = builder.build()
    ..layout(const ui.ParagraphConstraints(width: 80));
  final ui.PictureRecorder recorder = ui.PictureRecorder();
  final ui.Canvas canvas = ui.Canvas(recorder)..scale(scale);
  canvas.drawParagraph(paragraph, ui.Offset(0, physicalY / scale));
  final ui.Picture picture = recorder.endRecording();
  final ui.Image image = await picture.toImage(64, 80);
  final ByteData rgba = (await image.toByteData())!;
  final List<int> rows = <int>[
    for (int i = 0; i < 80; i++) rgba.getUint8((i * 64 + 20) * 4 + 3),
  ];
  final double baseline = paragraph.alphabeticBaseline * scale;
  image.dispose();
  picture.dispose();
  paragraph.dispose();
  return (baseline, rows);
}

void main() {
  test('embedded test glyph coverage at integer and fractional device origins', () async {
    const List<double> offsets = <double>[10, 10.25, 10.5, 10.75, 11];
    for (final (double size, double scale, List<int> starts) in <(double, double, List<int>)>[
      (42, 1, <int>[10, 10, 11, 11, 11]),
      (14, 3, <int>[11, 11, 12, 12, 12]),
    ]) {
      for (int i = 0; i < offsets.length; i++) {
        final (double baseline, List<int> rows) = await cover(
          pointSize: size,
          scale: scale,
          physicalY: offsets[i],
        );
        expect(baseline, 31.5);
        final int start = starts[i];
        expect(rows, <int>[
          for (int y = 0; y < rows.length; y++) if (y >= start && y < start + 42) 255 else 0,
        ], reason: '$size × $scale at ${offsets[i]}');
      }
    }
  });
}
