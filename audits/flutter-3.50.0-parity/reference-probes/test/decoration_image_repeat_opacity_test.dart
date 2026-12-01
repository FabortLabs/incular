import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Future<MemoryImage> blue(WidgetTester tester, int alpha) async {
  final provider = (await tester.runAsync(() async {
    final recorder = ui.PictureRecorder();
    ui.Canvas(recorder)
        .drawColor(ui.Color.fromARGB(alpha, 0, 0, 255), ui.BlendMode.src);
    final picture = recorder.endRecording();
    final image = await picture.toImage(8, 8);
    final png = (await image.toByteData(format: ui.ImageByteFormat.png))!;
    image.dispose();
    picture.dispose();
    return MemoryImage(
      png.buffer.asUint8List(png.offsetInBytes, png.lengthInBytes),
    );
  }))!;
  await precacheTestImage(provider);
  return provider;
}

Widget repeated(MemoryImage provider, double opacity) => SizedBox(
  width: 40,
  height: 8,
  child: DecoratedBox(
    decoration: BoxDecoration(
      image: DecorationImage(
        image: provider,
        fit: BoxFit.none,
        repeat: ImageRepeat.repeatX,
        alignment: Alignment.centerLeft,
        filterQuality: FilterQuality.none,
        opacity: opacity,
        isAntiAlias: true,
      ),
    ),
  ),
);

void main() {
  testWidgets(
    'DecorationImage applies opacity to each antialiased repeat tile',
    (WidgetTester tester) async {
      final opaque = await blue(tester, 255);
      final translucent = await blue(tester, 128);
      final key = GlobalKey();
      Future<List<int>> pixels(Widget child) async {
        final center = Center(child: child);
        await tester.pumpWidget(
          RepaintBoundary(
            key: key,
            child: Transform.translate(
              offset: const Offset(0.5, 0),
              child: center,
            ),
          ),
        );
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final image = (await tester.runAsync(() => boundary.toImage()))!;
        final rgba = (await tester.runAsync(
          () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
        ))!;
        image.dispose();
        return [
          for (var y = 298; y <= 301; y++)
            for (var x = 385; x <= 415; x++)
              rgba.getUint8((y * 800 + x) * 4 + 3),
        ];
      }

      final painted = await pixels(repeated(opaque, 0.5));
      final perTile = await pixels(repeated(translucent, 1));
      // Capture the opaque tiles first, then apply opacity to their
      // composite. An Opacity widget would let the engine distribute
      // the alpha during preroll and invalidate this control.
      final opaqueComposite = await pixels(repeated(opaque, 1));
      final grouped = opaqueComposite
          .map((a) => (a * 128 / 255).round())
          .toList();
      expect(painted, orderedEquals(perTile));
      for (var y = 298; y <= 301; y++) {
        for (var x = 385; x <= 415; x++) {
          final i = (y - 298) * 31 + x - 385;
          final isSeam = (x - 388) % 8 == 0;
          expect(painted[i], isSeam ? 112 : 128, reason: 'painted ($x, $y)');
          expect(grouped[i], isSeam ? 96 : 128, reason: 'grouped ($x, $y)');
        }
      }
    },
  );
}
