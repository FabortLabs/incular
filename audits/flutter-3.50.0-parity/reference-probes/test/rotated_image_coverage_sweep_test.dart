import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Painted image angle and extent sweep', (tester) async {
    final destination = Platform.environment['INCULAR_IMAGE_EDGE_SWEEP_DIR'];
    if (destination != null) Directory(destination).createSync(recursive: true);
    final png = (await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      ui.Canvas(recorder).drawRect(
        const ui.Rect.fromLTWH(0, 0, 100, 100),
        ui.Paint()..color = const ui.Color(0xff0000ff),
      );
      final picture = recorder.endRecording();
      final image = await picture.toImage(100, 100);
      try {
        final bytes = (await image.toByteData(format: ui.ImageByteFormat.png))!;
        return bytes.buffer.asUint8List(
          bytes.offsetInBytes,
          bytes.lengthInBytes,
        );
      } finally {
        image.dispose();
        picture.dispose();
      }
    }))!;
    final provider = MemoryImage(png);
    await precacheTestImage(provider);

    final boundaryKey = GlobalKey();
    for (final (side, degrees) in [
      for (final angle in [0, 1, 5, 17, 33, 45, 65, 89, 90, -1, -33])
        (100, angle),
      for (final width in [2, 7, 19])
        for (final angle in [17, 45, 89]) (width, angle),
    ]) {
      await tester.pumpWidget(
        RepaintBoundary(
          key: boundaryKey,
          child: Transform.rotate(
            angle: degrees * math.pi / 180,
            child: Center(
              child: SizedBox.square(
                dimension: side.toDouble(),
                child: Image(
                  image: provider,
                  fit: BoxFit.fill,
                  isAntiAlias: true,
                ),
              ),
            ),
          ),
        ),
      );
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundaryKey),
      );
      final crop = (await tester.runAsync(() async {
        final image = await boundary.toImage();
        try {
          expect((image.width, image.height), (800, 600));
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          final alpha = Uint8List(160 * 160);
          for (int y = 220; y < 380; y++) {
            for (int x = 320; x < 480; x++) {
              final rgba = data.getUint32((y * image.width + x) * 4);
              alpha[(y - 220) * 160 + x - 320] = rgba & 0xff;
              if (rgba & 0xff != 0) {
                expect(rgba >> 8, 0x0000ff);
              }
            }
          }
          return alpha;
        } finally {
          image.dispose();
        }
      }))!;
      expect(
        crop[80 * 160 + 80],
        greaterThan(0),
        reason: '$side px at $degrees°',
      );
      if (destination != null) {
        File('$destination/$side-$degrees.alpha8').writeAsBytesSync(crop);
      }
    }
  });
}
