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

class PanelTriangle extends CustomClipper<ui.Path> {
  const PanelTriangle();
  @override
  ui.Path getClip(ui.Size size) => ui.Path()
    ..moveTo(2.25, 2.5)
    ..lineTo(10.25, 6.5)
    ..lineTo(2.25, 10.5)
    ..close();
  @override
  bool shouldReclip(PanelTriangle oldClipper) => false;
}

class CutoutPainter extends CustomPainter {
  const CutoutPainter();

  @override
  void paint(ui.Canvas canvas, ui.Size size) {
    canvas.save();
    canvas.clipRect(
      const ui.Rect.fromLTWH(2.25, 2.5, 8, 8),
      clipOp: ui.ClipOp.difference,
    );
    canvas.drawRect(
      ui.Offset.zero & size,
      ui.Paint()..color = const ui.Color(0xffffffff),
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(CutoutPainter oldDelegate) => false;
}

Widget panel(String shape) {
  const child = ColoredBox(color: ui.Color(0xffffffff));
  return switch (shape) {
    'rectangle' => const ClipRect(
      clipBehavior: Clip.antiAlias,
      clipper: FractionalPanel(),
      child: child,
    ),
    'oval' => const ClipOval(
      clipBehavior: Clip.antiAlias,
      clipper: FractionalPanel(),
      child: child,
    ),
    'triangle' => const ClipPath(
      clipBehavior: Clip.antiAlias,
      clipper: PanelTriangle(),
      child: child,
    ),
    _ => const CustomPaint(painter: CutoutPainter()),
  };
}

void main() {
  for (final shape in ['rectangle', 'oval', 'triangle', 'cutout']) {
    testWidgets('A separate backdrop filter does not harden a $shape edge', (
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
                      Positioned(
                        left: 0,
                        top: 0,
                        width: 16,
                        height: 16,
                        child: panel(shape),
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
            boundary.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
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
}
