import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('reported placeholder bounds use the final rounded line descent', () async {
    final loader = FontLoader('Alignment Inter')
      ..addFont(File(Platform.environment['INCULAR_INTER_PATH']!).readAsBytes().then(ByteData.sublistView));
    await loader.load();
    for (final alignment in [ui.PlaceholderAlignment.belowBaseline,
        ui.PlaceholderAlignment.aboveBaseline, ui.PlaceholderAlignment.baseline]) {
      final baseline = alignment == ui.PlaceholderAlignment.baseline;
      final b = ui.ParagraphBuilder(ui.ParagraphStyle(fontFamily: 'Alignment Inter', fontSize: 14))
        ..pushStyle(ui.TextStyle(fontFamily: 'Alignment Inter', fontSize: 14))
        ..addText(baseline ? 'a' : 'before ')
        ..addPlaceholder(baseline ? 10 : 40, baseline ? 30 : 40, alignment,
          baseline: ui.TextBaseline.alphabetic, baselineOffset: baseline ? 20 : null)
        ..addText(baseline ? 'b' : ' after');
      final p = b.build()..layout(const ui.ParagraphConstraints(width: 1000));
      final box = p.getBoxesForPlaceholders().single;
      final line = p.computeLineMetrics().single;
      final (top, bottom, height, baselineY) = switch (alignment) {
        ui.PlaceholderAlignment.belowBaseline => (14.0, 54.0, 54.0, 14.0),
        ui.PlaceholderAlignment.aboveBaseline => (-0.376953125, 39.623046875, 43.0, 39.623046875),
        ui.PlaceholderAlignment.baseline => (0.0, 30.0, 30.0, 20.0),
        _ => throw StateError('unexpected alignment'),
      };
      expect(box.top, closeTo(top, 0.001));
      expect(box.bottom, closeTo(bottom, 0.001));
      expect(p.height, height);
      expect(line.baseline, closeTo(baselineY, 0.001));
      p.dispose();
    }
  });
}
