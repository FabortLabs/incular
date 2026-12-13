import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

typedef Segment = (ui.Offset, ui.Offset);

Future<Uint8List> capture(List<Segment> segments, bool compound) async {
  final recording = ui.PictureRecorder();
  final canvas = ui.Canvas(recording);
  final path = ui.Path();
  final paint = ui.Paint()
    ..color = const ui.Color(0xff455a64)
    ..style = ui.PaintingStyle.stroke
    ..strokeWidth = 2;
  for (final (start, end) in segments) {
    if (compound) {
      path
        ..moveTo(start.dx, start.dy)
        ..lineTo(end.dx, end.dy);
    } else {
      canvas.drawLine(start, end, paint);
    }
  }
  if (compound) canvas.drawPath(path, paint);
  final picture = recording.endRecording();
  final frame = await picture.toImage(160, 144);
  try {
    final data = (await frame.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    ))!;
    return data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
  } finally {
    frame.dispose();
    picture.dispose();
  }
}

void main() {
  test('compound disconnected and crossing diagonal strokes', () async {
    final dir = Platform.environment['INCULAR_COMPOUND_STROKE_DIR'];
    if (dir != null) Directory(dir).createSync(recursive: true);
    const a = (ui.Offset(16.25, 16.25), ui.Offset(112.25, 88.25));
    final scenarios = {
      'separated': [
        const (ui.Offset(10.5, 12.5), ui.Offset(74.5, 60.5)),
        const (ui.Offset(76.25, 125.25), ui.Offset(140.25, 77.25)),
      ],
      'parallel': [
        a,
        const (ui.Offset(16.25, 40.25), ui.Offset(112.25, 112.25)),
      ],
      'parallel-reversed': [
        const (ui.Offset(16.5, 88.5), ui.Offset(112.5, 16.5)),
        const (ui.Offset(112.5, 42.5), ui.Offset(16.5, 114.5)),
      ],
      'near-parallel': [
        a,
        const (ui.Offset(16.25, 17.25), ui.Offset(112.25, 89.25)),
      ],
      'crossing': [
        a,
        const (ui.Offset(16.25, 88.25), ui.Offset(112.25, 16.25)),
      ],
    };
    for (final entry in scenarios.entries) {
      final compound = await capture(entry.value, true);
      final separate = await capture(entry.value, false);
      final differences = [
        for (var i = 3; i < compound.length; i += 4)
          if (compound[i] != separate[i]) i ~/ 4,
      ];
      expect(differences, isNotEmpty, reason: entry.key);
      if (entry.key == 'separated') {
        // The general edge walker need not cover the same pixels as
        // two independent convex walks, even with empty rows between.
        final index = (14 * 160 + 10) * 4 + 3;
        expect([compound[index], separate[index]], [0, 1]);
      }
      if (dir != null) {
        File('$dir/flutter_${entry.key}_compound.rgba')
            .writeAsBytesSync(compound);
        File('$dir/flutter_${entry.key}_separate.rgba')
            .writeAsBytesSync(separate);
      }
    }
  });
}
