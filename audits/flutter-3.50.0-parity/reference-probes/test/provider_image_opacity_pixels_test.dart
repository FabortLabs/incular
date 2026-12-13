import 'dart:ui' as ui;

import 'package:flutter/animation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Provider image opacity scales only alpha in four image slots', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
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
    final source = MemoryImage(bytes);
    await precacheTestImage(source);
    await tester.pumpWidget(
      RepaintBoundary(
        key: key,
        child: Row(
          mainAxisAlignment: MainAxisAlignment.spaceAround,
          textDirection: TextDirection.ltr,
          children: [
            for (final alpha in [0.25, 0.5, 0.75, 1.0])
              Image(
                image: source,
                opacity: AlwaysStoppedAnimation<double>(alpha),
              ),
          ],
        ),
      ),
    );
    final boundary =
        key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    final image = await tester.runAsync(() => boundary.toImage());
    expect((image!.width, image.height), (800, 600));
    final data = (await tester.runAsync(
      () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
    ))!;
    for (var y = 0; y < 600; y++) {
      for (var x = 0; x < 800; x++) {
        final slot = x ~/ 200;
        final inside = y >= 250 && y < 350 && x % 200 >= 50 && x % 200 < 150;
        final expected = inside
            ? [
                0,
                0,
                255,
                [64, 128, 191, 255][slot],
              ]
            : [0, 0, 0, 0];
        final i = 4 * (y * 800 + x);
        for (var c = 0; c < 4; c++) {
          final actual = data.getUint8(i + c);
          if (actual != expected[c]) {
            fail(
              'Pixel ($x, $y) channel $c was $actual, expected ${expected[c]}',
            );
          }
        }
      }
    }
    image.dispose();
  });
}
