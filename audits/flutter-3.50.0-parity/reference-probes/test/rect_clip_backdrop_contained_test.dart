import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class FractionalPanel extends CustomClipper<ui.Rect> {
  const FractionalPanel();
  @override
  ui.Rect getClip(ui.Size size) => const ui.Rect.fromLTWH(2.25, 2.5, 8, 8);
  @override
  bool shouldReclip(FractionalPanel oldClipper) => false;
}

void main() {
  testWidgets('A backdrop inside ClipRect respects fractional coverage', (
    tester,
  ) async {
    final boundary = GlobalKey();
    final captures = <List<int>>[];
    for (final withFilter in [false, true]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox.square(
              dimension: 16,
              child: RepaintBoundary(
                key: boundary,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    const ColoredBox(color: ui.Color(0xff000000)),
                    ClipRect(
                      clipBehavior: Clip.antiAlias,
                      clipper: const FractionalPanel(),
                      child: withFilter
                          ? BackdropFilter(
                              filter: const ui.ColorFilter.mode(
                                ui.Color(0xffffffff),
                                ui.BlendMode.src,
                              ),
                              child: const SizedBox.expand(),
                            )
                          : const ColoredBox(color: ui.Color(0xffffffff)),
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
          final image = await render.toImage();
          try {
            final bytes = (await image.toByteData())!;
            return List.generate(16 * 16, (i) => bytes.getUint8(i * 4));
          } finally {
            image.dispose();
          }
        }))!,
      );
    }
    expect(captures[0][6 * 16 + 2], inExclusiveRange(0, 255));
    expect(captures[1], captures[0]);
  });
}
