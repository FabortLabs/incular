import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('moving an invalidated boundary replaces its painted footprint', (
    tester,
  ) async {
    final outer = GlobalKey();
    final inner = GlobalKey();
    const blue = Color(0xff141edc);
    const red = Color(0xffdc1e28);
    const green = Color(0xff1ed23c);

    Widget scene(bool padded, Color color) {
      final boundary = RepaintBoundary(
        key: inner,
        child: SizedBox(width: 16, height: 16, child: ColoredBox(color: color)),
      );
      return Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            width: 120,
            height: 120,
            child: RepaintBoundary(
              key: outer,
              child: Stack(
                children: [
                  if (padded)
                    Padding(padding: const EdgeInsets.all(50), child: boundary)
                  else
                    boundary,
                ],
              ),
            ),
          ),
        ),
      );
    }

    Future<Uint8List> pixels() async {
      final capture = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(outer),
      );
      return (await tester.runAsync(() async {
        final image = await capture.toImage();
        try {
          final data = await image.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          );
          return data!.buffer.asUint8List();
        } finally {
          image.dispose();
        }
      }))!;
    }

    Future<void> check(int origin, List<int> inside) async {
      final rgba = await pixels();
      expect(rgba.length, 120 * 120 * 4);
      for (int y = 0; y < 120; y++) {
        for (int x = 0; x < 120; x++) {
          final within =
              x >= origin && x < origin + 16 && y >= origin && y < origin + 16;
          final index = (y * 120 + x) * 4;
          final expected = within ? inside : const [0, 0, 0, 0];
          for (int i = 0; i < 4; i++) {
            if (rgba[index + i] != expected[i]) {
              fail(
                'pixel ($x, $y): ${rgba.sublist(index, index + 4)}, expected $expected',
              );
            }
          }
        }
      }
    }

    await tester.pumpWidget(scene(false, blue));
    await check(0, [20, 30, 220, 255]);
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(inner),
    );
    final layer = boundary.debugLayer;

    boundary.markNeedsCompositingBitsUpdate();
    await tester.pumpWidget(scene(true, red));
    expect(tester.renderObject(find.byKey(inner)), same(boundary));
    expect(boundary.debugLayer, same(layer));
    await check(50, [220, 30, 40, 255]);

    boundary.markNeedsCompositingBitsUpdate();
    await tester.pumpWidget(scene(false, green));
    expect(tester.renderObject(find.byKey(inner)), same(boundary));
    expect(boundary.debugLayer, same(layer));
    await check(0, [30, 210, 60, 255]);
  });
}
