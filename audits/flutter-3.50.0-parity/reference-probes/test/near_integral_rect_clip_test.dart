import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class EdgeClipper extends CustomClipper<ui.Rect> {
  const EdgeClipper(this.edge);
  final double edge;

  @override
  ui.Rect getClip(ui.Size size) => ui.Rect.fromLTWH(edge, 4, 8, 8);

  @override
  bool shouldReclip(EdgeClipper oldClipper) => edge != oldClipper.edge;
}

Future<List<int>> mask(
  double edgeDelta,
  bool rounded,
  bool softParent, {
  double width = 8,
}) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  if (softParent) {
    canvas.clipRect(const ui.Rect.fromLTRB(1.25, 1.25, 14.75, 14.75));
  }
  final rect = ui.Rect.fromLTWH(4 + edgeDelta, 4, width, 8);
  if (rounded) {
    canvas.clipRRect(ui.RRect.fromRectAndRadius(rect, ui.Radius.zero));
  } else {
    canvas.clipRect(rect);
  }
  canvas.drawPaint(ui.Paint()..color = const ui.Color(0xffffffff));
  final picture = recorder.endRecording();
  final image = await picture.toImage(16, 16);
  try {
    final bytes = (await image.toByteData())!;
    return List.generate(16 * 16, (i) => bytes.getUint8(i * 4 + 3));
  } finally {
    image.dispose();
    picture.dispose();
  }
}

void main() {
  testWidgets('A mounted ClipRect switches coverage at one eighth of a pixel', (
    tester,
  ) async {
    final boundaryKey = GlobalKey();
    const childKey = ValueKey('clip child');
    Element? childElement;
    for (final edge in [4.0625, 4.125, 4.0625]) {
      await tester.pumpWidget(
        Center(
          child: SizedBox.square(
            dimension: 16,
            child: RepaintBoundary(
              key: boundaryKey,
              child: ClipRect(
                clipBehavior: Clip.antiAlias,
                clipper: EdgeClipper(edge),
                child: const ColoredBox(
                  key: childKey,
                  color: ui.Color(0xffffffff),
                ),
              ),
            ),
          ),
        ),
      );
      final live = tester.element(find.byKey(childKey));
      childElement ??= live;
      expect(live, same(childElement));
      final boundary =
          boundaryKey.currentContext!.findRenderObject()!
              as RenderRepaintBoundary;
      final alpha = (await tester.runAsync(() async {
        final image = await boundary.toImage();
        try {
          final bytes = (await image.toByteData())!;
          return bytes.getUint8((8 * 16 + 4) * 4 + 3);
        } finally {
          image.dispose();
        }
      }))!;
      expect(alpha, edge == 4.125 ? inExclusiveRange(0, 255) : 255);
    }
  });

  testWidgets('Near-integral clip fast path requires a hard parent', (
    tester,
  ) async {
    await tester.runAsync(() async {
      for (final rounded in [false, true]) {
        final center = await mask(0, rounded, false);
        for (final delta in [-0.125, -0.0625, 0.0625]) {
          expect(
            await mask(delta, rounded, false),
            center,
            reason: '$delta, rrect: $rounded',
          );
        }
        final threshold = await mask(0.125, rounded, false);
        final softNested = await mask(0.0625, rounded, true);
        expect(threshold[8 * 16 + 4], inExclusiveRange(0, 255));
        expect(softNested[8 * 16 + 4], inExclusiveRange(0, 255));
        expect(
          await mask(0.015625, rounded, false, width: 0.0625),
          everyElement(0),
        );
      }
    });
  });
}
