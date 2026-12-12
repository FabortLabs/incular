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

Widget repeated(
  MemoryImage provider,
  double opacity, {
  ui.ColorFilter? colorFilter,
}) => SizedBox(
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
        colorFilter: colorFilter,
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
      final transparent = await blue(tester, 0);
      final key = GlobalKey();
      Future<List<int>> pixels(
        Widget child, {
        bool straightRgba = false,
      }) async {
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
              for (final component in straightRgba ? [0, 1, 2, 3] : [3])
                rgba.getUint8((y * 800 + x) * 4 + component),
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

      final tinted = await pixels(
        repeated(
          opaque,
          0.5,
          colorFilter: const ui.ColorFilter.mode(
            ui.Color(0x8000FF00),
            ui.BlendMode.srcIn,
          ),
        ),
        straightRgba: true,
      );
      final replaced = await pixels(
        repeated(
          transparent,
          0,
          colorFilter: const ui.ColorFilter.mode(
            ui.Color(0x8000FF00),
            ui.BlendMode.src,
          ),
        ),
        straightRgba: true,
      );
      for (var y = 298; y <= 301; y++) {
        for (var x = 385; x <= 415; x++) {
          final i = ((y - 298) * 31 + x - 385) * 4;
          final isSeam = (x - 388) % 8 == 0;
          expect(tinted.sublist(i, i + 4), [
            0,
            255,
            0,
            isSeam ? 60 : 64,
          ], reason: 'alpha tint over half-opacity image tile ($x, $y)');
          expect(replaced.sublist(i, i + 4), [
            0,
            255,
            0,
            isSeam ? 112 : 128,
          ], reason: 'source replacement over transparent tile ($x, $y)');
        }
      }
    },
  );
}
