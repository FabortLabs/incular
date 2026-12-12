import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final animated in [false, true]) {
    testWidgets(
      'RepaintBoundary snapshots the visible frame with dirty transparent '
      '${animated ? 'FadeTransition' : 'Opacity'} content',
      (tester) async {
        final animation = AnimationController(vsync: tester);
        addTearDown(animation.dispose);
        final sourceRecorder = ui.PictureRecorder();
        ui.Canvas(sourceRecorder)
            .drawColor(const ui.Color(0xffffffff), ui.BlendMode.src);
        final picture = sourceRecorder.endRecording();
        final source = (await tester.runAsync(() => picture.toImage(20, 20)))!;
        picture.dispose();
        addTearDown(source.dispose);
        final boundaryKey = GlobalKey();
        const red = ui.Color(0xffff0000);
        const blue = ui.Color(0xff0000ff);
        const green = ui.Color(0xff00ff00);
        ui.Color? previousTint;
        for (final (alpha, tint, visible) in [
          (0.0, blue, false),
          (0.001, green, false),
          (1.0, green, true),
          (0.0, green, false),
          (0.0, blue, false),
          (1.0, blue, true),
        ]) {
          animation.value = alpha;
          if (!animated || previousTint != tint) {
            final child = RawImage(
              image: source,
              width: 20,
              height: 20,
              color: tint,
              colorBlendMode: ui.BlendMode.src,
            );
            await tester.pumpWidget(
              RepaintBoundary(
                key: boundaryKey,
                child: Directionality(
                  textDirection: TextDirection.ltr,
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      const ColoredBox(color: red),
                      Center(
                        child: animated
                            ? FadeTransition(opacity: animation, child: child)
                            : Opacity(opacity: alpha, child: child),
                      ),
                    ],
                  ),
                ),
              ),
            );
          } else {
            await tester.pump();
          }
          previousTint = tint;

          final boundary =
              boundaryKey.currentContext!.findRenderObject()!
                  as RenderRepaintBoundary;
          final image = (await tester.runAsync(() => boundary.toImage()))!;
          expect((image.width, image.height), (800, 600));
          final bytes = (await tester.runAsync(
            () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
          ))!;
          image.dispose();
          final expectedInk = tint == green ? 0x00ff00ff : 0x0000ffff;
          for (var y = 0; y < 600; y++) {
            for (var x = 0; x < 800; x++) {
              final ink = visible && x >= 390 && x < 410 && y >= 290 && y < 310;
              final actual = bytes.getUint32((y * 800 + x) * 4);
              final expected = ink ? expectedInk : 0xff0000ff;
              if (actual != expected) {
                fail(
                  'alpha=$alpha tint=$tint at ($x, $y): $actual != $expected',
                );
              }
            }
          }
        }
      },
    );
  }
}
