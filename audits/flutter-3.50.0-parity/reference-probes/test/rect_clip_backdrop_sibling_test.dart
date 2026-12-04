import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/widgets.dart';

class FractionalPanel extends CustomClipper<ui.Rect> {
  const FractionalPanel();
  @override
  ui.Rect getClip(ui.Size size) => const ui.Rect.fromLTWH(2.25, 2.5, 8, 8);
  @override
  bool shouldReclip(FractionalPanel oldClipper) => false;
}

void main() {
  testWidgets('A separate backdrop filter does not harden a clip edge', (
    tester,
  ) async {
    final boundary = GlobalKey();
    final captures = <List<int>>[];
    final rightSamples = <int>[];
    for (final withFilter in [false, true]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox(
              width: 48,
              height: 24,
              child: RepaintBoundary(
                key: boundary,
                child: Stack(
                  children: [
                    const Positioned(
                      left: 0,
                      top: 0,
                      width: 16,
                      height: 16,
                      child: ClipRect(
                        clipBehavior: Clip.antiAlias,
                        clipper: FractionalPanel(),
                        child: ColoredBox(color: ui.Color(0xffffffff)),
                      ),
                    ),
                    const Positioned(
                      left: 30,
                      top: 4,
                      width: 4,
                      height: 4,
                      child: ColoredBox(color: ui.Color(0xffff0000)),
                    ),
                    if (withFilter)
                      Positioned(
                        left: 28,
                        top: 0,
                        width: 16,
                        height: 16,
                        child: ClipRect(
                          child: BackdropFilter(
                            filter: ui.ImageFilter.blur(sigmaX: 1, sigmaY: 1),
                            child: const SizedBox.expand(),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final render =
          boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      captures.add(
        (await tester.runAsync(() async {
          final ui.Image image = await render.toImage();
          try {
            final bytes = (await image.toByteData())!;
            rightSamples.add(bytes.getUint8((6 * 48 + 29) * 4 + 3));
            return List.generate(16 * 16, (i) {
              final y = i ~/ 16;
              final x = i % 16;
              return bytes.getUint8((y * 48 + x) * 4 + 3);
            });
          } finally {
            image.dispose();
          }
        }))!,
      );
    }
    expect(captures[0][6 * 16 + 2], inExclusiveRange(0, 255));
    expect(captures[1], captures[0]);
    expect(rightSamples.first, 0);
    expect(rightSamples.last, greaterThan(0));
  });
}
