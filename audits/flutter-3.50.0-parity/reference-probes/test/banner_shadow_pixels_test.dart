import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('diagonal banner blur styles preserve their mask sides', (
    tester,
  ) async {
    final oldShadows = debugDisableShadows;
    debugDisableShadows = false;
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(128, 128);
    addTearDown(() {
      debugDisableShadows = oldShadows;
      tester.view.reset();
    });
    Future<Uint8List> capture(
      BlurStyle style,
      double radius, {
      Offset offset = Offset.zero,
      double spread = 0,
    }) async {
      // A fresh painter avoids relying on its shouldRepaint list when
      // changing shadow-only configuration.
      final key = GlobalKey();
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Banner(
              message: '',
              location: BannerLocation.topEnd,
              color: const Color(0),
              shadow: BoxShadow(
                color: const Color(0x71008000),
                blurStyle: style,
                blurRadius: radius,
                offset: offset,
                spreadRadius: spread,
              ),
              child: const ColoredBox(color: Color(0xffffffff)),
            ),
          ),
        ),
      );
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final data = await tester.runAsync(() async {
        final image = await boundary.toImage();
        try {
          expect((image.width, image.height), (128, 128));
          return (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!.buffer.asUint8List();
        } finally {
          image.dispose();
        }
      });
      return data!;
    }

    final normal = await capture(BlurStyle.normal, 8);
    final same = await capture(
      BlurStyle.normal,
      8,
      offset: const Offset(13, -7),
      spread: 22,
    );
    final solid = await capture(BlurStyle.solid, 8);
    final outer = await capture(BlurStyle.outer, 8);
    final inner = await capture(BlurStyle.inner, 8);
    final sharp = await capture(BlurStyle.normal, 0);
    expect(normal, orderedEquals(same));
    List<int> sample(Uint8List pixels, int x, int y) {
      final index = (y * 128 + x) * 4;
      return pixels.sublist(index, index + 4);
    }

    List<int> center(Uint8List pixels) => sample(pixels, 104, 24);
    List<int> halo(Uint8List pixels) => sample(pixels, 110, 18);
    const white = <int>[255, 255, 255, 255];
    for (final pixels in [normal, solid, outer, inner, sharp]) {
      expect(sample(pixels, 4, 90), white);
    }
    expect(center(normal)[0], lessThan(halo(normal)[0]));
    expect(halo(normal)[0], lessThan(255));
    expect(center(outer), white);
    expect(halo(outer)[0], lessThan(255));
    expect(center(inner)[0], lessThan(255));
    expect(halo(inner), white);
    expect(halo(sharp), white);
    expect(center(solid), center(sharp));
  });
}
