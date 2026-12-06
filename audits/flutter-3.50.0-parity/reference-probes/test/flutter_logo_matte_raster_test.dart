import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (name, matte) in [
    ('light', const Color(0xFFFFFFFF)),
    ('dark', const Color(0xFF161C27)),
  ]) {
    testWidgets('Capture the complete default logo over a $name matte', (
      tester,
    ) async {
      final key = GlobalKey();
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: ColoredBox(
            color: matte,
            child: Container(decoration: const FlutterLogoDecoration()),
          ),
        ),
      );
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      expect(boundary.size, const Size(800, 600));
      final bytes = await tester.runAsync(() async {
        final image = await boundary.toImage(pixelRatio: 1);
        try {
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          return data.buffer.asUint8List(
            data.offsetInBytes,
            data.lengthInBytes,
          );
        } finally {
          image.dispose();
        }
      });
      expect(bytes!.length, 800 * 600 * 4);
      final matteBytes = [
        (matte.r * 255).round(),
        (matte.g * 255).round(),
        (matte.b * 255).round(),
        255,
      ];
      expect(bytes.take(4), matteBytes);
      List<int> pixel(int x, int y) =>
          bytes.sublist((800 * y + x) * 4, (800 * y + x) * 4 + 4);
      for (final y in [30, 569]) {
        expect(pixel(532, y), matteBytes);
      }
      expect(pixel(532, 31), [84, 197, 248, 255]);
      File('flutter-logo-$name-800x600.rgba').writeAsBytesSync(bytes);
    });
  }
}
