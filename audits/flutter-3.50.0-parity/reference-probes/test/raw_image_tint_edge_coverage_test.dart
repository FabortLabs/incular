import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'RawImage paints opacity and tint before geometric edge coverage',
    (tester) async {
      final sourceRecorder = ui.PictureRecorder();
      ui.Canvas(sourceRecorder)
          .drawColor(const ui.Color(0xff0000ff), ui.BlendMode.src);
      final sourcePicture = sourceRecorder.endRecording();
      final source = (await tester.runAsync(
        () => sourcePicture.toImage(20, 20),
      ))!;
      sourcePicture.dispose();
      addTearDown(source.dispose);
      final key = GlobalKey();
      Future<List<int>> draw({
        bool tint = false,
        double opacity = 1,
        bool hideGroup = false,
        bool invertDifference = false,
      }) async {
        final image = RawImage(
          image: source,
          width: 20,
          height: 20,
          isAntiAlias: true,
          opacity: AlwaysStoppedAnimation(opacity),
          color: invertDifference
              ? const ui.Color(0xff000000)
              : tint
              ? const ui.Color(0xff00ff00)
              : null,
          colorBlendMode: invertDifference
              ? ui.BlendMode.difference
              : tint
              ? ui.BlendMode.src
              : null,
          invertColors: invertDifference,
        );
        await tester.pumpWidget(
          RepaintBoundary(
            key: key,
            child: Center(
              child: Transform.rotate(
                angle: math.pi / 180,
                alignment: Alignment.center,
                child: hideGroup ? Opacity(opacity: 0, child: image) : image,
              ),
            ),
          ),
        );
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final captured = (await tester.runAsync(() => boundary.toImage()))!;
        final pixels = (await tester.runAsync(
          () => captured.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
        ))!;
        captured.dispose();
        return [
          for (var y = 285; y < 315; y++)
            for (var x = 385; x < 415; x++)
              for (var c = 0; c < 4; c++)
                pixels.getUint8((y * 800 + x) * 4 + c),
        ];
      }

      final original = await draw();
      expect(
        [for (var i = 3; i < original.length; i += 4) original[i]]
            .any((alpha) => alpha > 0 && alpha < 255),
        isTrue,
      );
      for (final opacity in [1.0, 0.5, 0.0]) {
        final changed = await draw(tint: true, opacity: opacity);
        for (var i = 0; i < changed.length; i += 4) {
          final alpha = original[i + 3];
          expect(
            changed.sublist(i, i + 4),
            alpha == 0 ? [0, 0, 0, 0] : [0, 255, 0, alpha],
            reason: 'RGBA pixel ${i ~/ 4}, opacity=$opacity',
          );
        }
      }
      for (final invisible in [
        await draw(opacity: 0),
        await draw(tint: true, opacity: 0, hideGroup: true),
      ]) {
        expect(invisible.every((byte) => byte == 0), isTrue);
      }
      final restoredWhite = await draw(opacity: 0, invertDifference: true);
      for (var i = 0; i < restoredWhite.length; i += 4) {
        final alpha = original[i + 3];
        expect(
          restoredWhite.sublist(i, i + 4),
          alpha == 0 ? [0, 0, 0, 0] : [255, 255, 255, alpha],
        );
      }
    },
  );
}
