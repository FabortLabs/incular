import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Future<MemoryImage> blueProvider(WidgetTester tester) async {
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
  return provider;
}

void main() {
  testWidgets('Rotated images switch between fractional and hard edge alpha', (
    WidgetTester tester,
  ) async {
    final provider = await blueProvider(tester);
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
      final alphaCrop = Uint8List(120 * 120);
      for (var y = 240; y < 360; y++) {
        for (var x = 340; x < 460; x++) {
          final pixel = (y * 800 + x) * 4;
          final alpha = raw.getUint8(pixel + 3);
          alphaCrop[(y - 240) * 120 + x - 340] = alpha;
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
      if (aa) {
        expect((opaque, mixed), (9792, 388));
        final output = Platform.environment['INCULAR_ROTATED_EDGE_ALPHA_FILE'];
        if (output != null) {
          File(output).writeAsBytesSync(alphaCrop);
        }
      } else {
        expect((opaque, mixed), (9999, 0));
      }
      image.dispose();
    }
  });

  testWidgets('Rotated decoration image opts into the same edge coverage', (
    WidgetTester tester,
  ) async {
    final provider = await blueProvider(tester);
    final key = GlobalKey();
    Future<Uint8List> draw(Widget child) async {
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: Transform.rotate(angle: math.pi / 180, child: child),
        ),
      );
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final raster = (await tester.runAsync(() => boundary.toImage()))!;
      final bytes = (await tester.runAsync(
        () => raster.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
      ))!;
      raster.dispose();
      return bytes.buffer.asUint8List(bytes.offsetInBytes, bytes.lengthInBytes);
    }

    for (final aa in [false, true]) {
      final image = await draw(Image(image: provider, isAntiAlias: aa));
      final decoration = await draw(
        Center(
          child: SizedBox.square(
            dimension: 100,
            child: DecoratedBox(
              decoration: BoxDecoration(
                image: DecorationImage(image: provider, isAntiAlias: aa),
              ),
            ),
          ),
        ),
      );
      expect(decoration, orderedEquals(image));
    }
  });

  testWidgets('Rotated nine-slice does not shade patch boundaries', (
    WidgetTester tester,
  ) async {
    final result = await tester.runAsync(() async {
      final source = ui.PictureRecorder();
      ui.Canvas(source).drawColor(const ui.Color(0xff0000ff), ui.BlendMode.src);
      final sourcePicture = source.endRecording();
      final image = await sourcePicture.toImage(30, 30);
      sourcePicture.dispose();
      final results = <({int opaque, int partial, int center})>[];
      try {
        for (final aa in [false, true]) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder)
            ..translate(100, 100)
            ..rotate(math.pi / 180);
          canvas.drawImageNine(
            image,
            const ui.Rect.fromLTWH(10, 10, 10, 10),
            const ui.Rect.fromLTWH(-50, -50, 100, 100),
            ui.Paint()..isAntiAlias = aa,
          );
          final picture = recorder.endRecording();
          final raster = await picture.toImage(200, 200);
          picture.dispose();
          final rgba = (await raster.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          raster.dispose();
          var partial = 0;
          var opaque = 0;
          for (var i = 3; i < rgba.lengthInBytes; i += 4) {
            final a = rgba.getUint8(i);
            if (a == 255) {
              opaque++;
            } else if (a != 0) {
              partial++;
            }
          }
          results.add((
            opaque: opaque,
            partial: partial,
            center: rgba.getUint32((100 * 200 + 100) * 4),
          ));
        }
      } finally {
        image.dispose();
      }
      return results;
    });
    expect(result, isNotNull);
    expect(result!.map((r) => r.center), [0x0000ffff, 0x0000ffff]);
    expect(result.map((r) => (r.opaque, r.partial)), [(9999, 0), (9999, 0)]);
  });
}
