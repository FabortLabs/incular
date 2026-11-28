import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('ellipsis marker cannot ligate with the retained source glyph', () async {
    const family = 'ParityMarkerSerif';
    final file = File(Platform.environment['INCULAR_PARITY_LIGATURE_FONT']!);
    final loaded = ByteData.sublistView(await file.readAsBytes());
    await (FontLoader(family)..addFont(Future.value(loaded))).load();
    const style = TextStyle(inherit: false, fontSize: 40, fontFamily: family);
    TextPainter painter(String source, {String? marker}) => TextPainter(
      text: TextSpan(text: source, style: style),
      textDirection: TextDirection.ltr,
      ellipsis: marker,
    );
    double advance(String source) {
      final result = painter(source)..layout();
      final width = result.width;
      result.dispose();
      return width;
    }

    final f = advance('f');
    for (final marker in ['i', '#']) {
      final width = f + advance(marker) + 0.2;
      final result = painter('fWWWW', marker: marker)..layout(maxWidth: width);
      expect(result.didExceedMaxLines, isTrue);
      expect(result.computeLineMetrics().single.width, closeTo(f, 0.02));
      final first = result.getBoxesForSelection(
        const TextSelection(baseOffset: 0, extentOffset: 1),
      );
      expect(first, hasLength(1));
      expect(
        first.single.right - first.single.left,
        closeTo(f + advance(marker), 0.02),
      );
      expect(
        result.getBoxesForSelection(const TextSelection(baseOffset: 1, extentOffset: 2)),
        isEmpty,
      );
      result.dispose();
    }
  });
}
