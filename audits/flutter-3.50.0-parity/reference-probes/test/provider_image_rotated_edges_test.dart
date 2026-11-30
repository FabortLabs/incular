import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Rotated images switch between fractional and hard edge alpha', (
    WidgetTester tester,
  ) async {
    final bytes = (await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      ui.Canvas(recorder).drawRect(
        const ui.Rect.fromLTWH(0, 0, 100, 100),
        ui.Paint()..color = const ui.Color(0xff0000ff),
      );
      final picture = recorder.endRecording();
      final image = await picture.toImage(100, 100);
      final data = (await image.toByteData(format: ui.ImageByteFormat.png))!;
      image.dispose();
      picture.dispose();
      return data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
    }))!;
    final provider = MemoryImage(bytes);
    await precacheTestImage(provider);
    final key = GlobalKey();
    for (final aa in [true, false]) {
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: Transform.rotate(
            angle: math.pi / 180,
            child: Image(image: provider, isAntiAlias: aa),
          ),
        ),
      );
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final image = await tester.runAsync(() => boundary.toImage());
      expect((image!.width, image.height), (800, 600));
      final raw = (await tester.runAsync(
        () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
      ))!;
      var opaque = 0;
      var mixed = 0;
      for (var y = 240; y < 360; y++) {
        for (var x = 340; x < 460; x++) {
          final pixel = (y * 800 + x) * 4;
          final alpha = raw.getUint8(pixel + 3);
          if (alpha == 255) {
            opaque++;
          } else if (alpha != 0) {
            mixed++;
          }
        }
      }
      debugPrint('aa=$aa opaque=$opaque partial=$mixed');
      final center = (300 * 800 + 400) * 4;
      expect(raw.getUint32(center), 0x0000ffff);
      expect(opaque, greaterThan(9500));
      if (aa) {
        expect(mixed, greaterThan(100));
      } else {
        expect(mixed, 0);
      }
      image.dispose();
    }
  });
}
