import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('filtered nine-slice paints every inside pixel and no halo', (
    tester,
  ) async {
    final png = (await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      ui.Canvas(recorder).drawColor(const Color(0xff0000ff), ui.BlendMode.src);
      final picture = recorder.endRecording();
      final image = await picture.toImage(100, 100);
      final encoded = (await image.toByteData(format: ui.ImageByteFormat.png))!;
      image.dispose();
      picture.dispose();
      return encoded.buffer.asUint8List(
        encoded.offsetInBytes,
        encoded.lengthInBytes,
      );
    }))!;
    final provider = MemoryImage(png);
    await precacheTestImage(provider);
    final capture = GlobalKey();

    Future<ByteData> draw(
      bool aa, {
      ui.ColorFilter? filter = const ui.ColorFilter.mode(
        Color(0xff00ff00),
        ui.BlendMode.src,
      ),
      bool nine = true,
      bool invert = true,
      double opacity = 0.5,
    }) async {
      await tester.pumpWidget(
        RepaintBoundary(
          key: capture,
          child: Center(
            child: DecoratedBox(
              decoration: BoxDecoration(
                image: DecorationImage(
                  image: provider,
                  colorFilter: filter,
                  fit: BoxFit.contain,
                  alignment: Alignment.bottomLeft,
                  centerSlice: nine
                      ? const Rect.fromLTWH(10, 20, 30, 40)
                      : null,
                  repeat: ImageRepeat.repeatY,
                  opacity: opacity,
                  filterQuality: FilterQuality.high,
                  invertColors: invert,
                  isAntiAlias: aa,
                ),
              ),
              child: const SizedBox.square(dimension: 100),
            ),
          ),
        ),
      );
      final boundary =
          capture.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final image = (await tester.runAsync(() => boundary.toImage()))!;
      expect((image.width, image.height), (800, 600));
      final rgba = (await tester.runAsync(
        () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
      ))!;
      image.dispose();
      return rgba;
    }

    final aliasOff = await draw(false);
    final result = await draw(true);
    final center = result.getUint32((300 * 800 + 400) * 4);
    debugPrint(
      'Flutter nine-slice center: ${center.toRadixString(16).padLeft(8, '0')}',
    );
    expect(center, 0xff00ffff);
    for (final nine in [false, true]) {
      final none = await draw(true, nine: nine, filter: null, invert: false);
      final opaque = await draw(true, nine: nine);
      final half = await draw(
        true,
        nine: nine,
        filter: const ui.ColorFilter.mode(Color(0x8000ff00), ui.BlendMode.src),
      );
      final srcIn = await draw(
        true,
        nine: nine,
        filter: const ui.ColorFilter.mode(
          Color(0x8000ff00),
          ui.BlendMode.srcIn,
        ),
      );
      final zero = await draw(true, nine: nine, opacity: 0);
      expect(
        [
          none,
          opaque,
          half,
          srcIn,
          zero,
        ].map((value) => value.getUint32((300 * 800 + 400) * 4)),
        [0x0000ff80, 0xff00ffff, 0x800080ff, 0x400040ff, 0xff00ffff],
        reason:
            'nine=$nine: no filter, src, half-src, half-src-in, zero-opacity-src',
      );
    }
    for (var y = 0; y < 600; y++) {
      for (var x = 0; x < 800; x++) {
        final at = (y * 800 + x) * 4;
        final expected = x >= 350 && x < 450 && y >= 250 && y < 350
            ? center
            : 0;
        final value = result.getUint32(at);
        if (value != expected || aliasOff.getUint32(at) != expected) {
          fail(
            'Unexpected nine-slice coverage at ($x,$y): 0x${value.toRadixString(16)}',
          );
        }
      }
    }
  });
}
