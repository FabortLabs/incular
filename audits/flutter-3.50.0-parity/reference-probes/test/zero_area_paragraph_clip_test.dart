import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a zero-area transform only clips paragraph ink when requested', (
    WidgetTester tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(100, 100);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    const Key transform = ValueKey<String>('zero transform');
    const Key boundary = ValueKey<String>('capture boundary');

    Future<ByteData> capture(
      String text,
      Clip clip, {
      required bool removeHeight,
    }) async {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: RepaintBoundary(
            key: boundary,
            child: ColoredBox(
              color: const Color(0xFFFFFFFF),
              child: Center(
                child: SizedBox.shrink(
                  child: ConstraintsTransformBox(
                    key: transform,
                    alignment: removeHeight
                        ? Alignment.topLeft
                        : Alignment.center,
                    constraintsTransform: removeHeight
                        ? ConstraintsTransformBox.unconstrained
                        : ConstraintsTransformBox.widthUnconstrained,
                    clipBehavior: clip,
                    child: Text(
                      text,
                      style: const TextStyle(
                        color: Color(0xFFFF00FF),
                        fontSize: 16,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      expect(tester.getSize(find.byKey(transform)), Size.zero);
      expect(tester.takeException(), isNull);
      final RenderRepaintBoundary render = tester.renderObject(
        find.byKey(boundary),
      );
      return (await tester.runAsync(() async {
        final ui.Image image = await render.toImage();
        try {
          expect((image.width, image.height), (100, 100));
          return (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
        } finally {
          image.dispose();
        }
      }))!;
    }

    int ink(ByteData pixels) {
      int count = 0;
      for (int i = 0; i < pixels.lengthInBytes; i += 4) {
        if (pixels.getUint8(i) == 255 &&
            pixels.getUint8(i + 1) < 128 &&
            pixels.getUint8(i + 2) == 255 &&
            pixels.getUint8(i + 3) == 255) {
          final int pixel = i ~/ 4;
          expect(pixel % 100, greaterThanOrEqualTo(50));
          expect(pixel ~/ 100, greaterThanOrEqualTo(50));
          count++;
        }
      }
      return count;
    }

    final ByteData empty = await capture('', Clip.none, removeHeight: false);
    expect(find.byKey(transform), paints..paragraph());
    expect(ink(empty), 0);
    final ByteData overflowing = await capture(
      'Ink',
      Clip.none,
      removeHeight: true,
    );
    expect(ink(overflowing), greaterThan(0));
    final ByteData clipped = await capture(
      'Ink',
      Clip.hardEdge,
      removeHeight: true,
    );
    expect(ink(clipped), 0);
  });
}
