import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

enum _Surface { path, oval, rounded }

void main() {
  testWidgets(
    'elevated physical surfaces isolate the backing, not the shadow',
    (WidgetTester tester) async {
      final old = debugDisableShadows;
      debugDisableShadows = false;
      addTearDown(() => debugDisableShadows = old);
      final key = GlobalKey();
      const white = Color(0xffffffff);
      const red = Color(0xffff0000);
      const black = Color(0xff000000);

      Future<Uint8List> capture(_Surface kind, Clip clip, Color shadow) async {
        const child = ColoredBox(color: white);
        final Widget physical = switch (kind) {
          _Surface.path => PhysicalShape(
            clipper: const ShapeBorderClipper(
              shape: BeveledRectangleBorder(
                borderRadius: BorderRadius.all(Radius.circular(11.5)),
              ),
            ),
            color: red,
            shadowColor: shadow,
            elevation: 8,
            clipBehavior: clip,
            child: child,
          ),
          _Surface.oval || _Surface.rounded => PhysicalModel(
            shape: kind == _Surface.oval ? BoxShape.circle : BoxShape.rectangle,
            borderRadius: const BorderRadius.all(Radius.circular(11.5)),
            color: red,
            shadowColor: shadow,
            elevation: 8,
            clipBehavior: clip,
            child: child,
          ),
        };
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: RepaintBoundary(
                key: key,
                child: ColoredBox(
                  color: white,
                  child: SizedBox.square(
                    dimension: 100,
                    child: Center(
                      child: SizedBox.square(dimension: 40, child: physical),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        return (await tester.runAsync(() async {
          final image = await boundary.toImage();
          try {
            expect((image.width, image.height), (100, 100));
            return (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
                .buffer
                .asUint8List();
          } finally {
            image.dispose();
          }
        }))!;
      }

      bool hasRedFringe(Uint8List pixels) {
        for (var i = 0; i < pixels.length; i += 4) {
          if (pixels[i] > pixels[i + 1]) {
            return true;
          }
        }
        return false;
      }

      for (final kind in _Surface.values) {
        expect(
          hasRedFringe(await capture(kind, Clip.antiAlias, black)),
          isTrue,
          reason: kind.name,
        );
        for (final shadow in [black, const Color(0x00000000)]) {
          final pixels = await capture(
            kind,
            Clip.antiAliasWithSaveLayer,
            shadow,
          );
          expect(hasRedFringe(pixels), isFalse, reason: kind.name);
          int pixel(int x, int y) =>
              ByteData.sublistView(pixels).getUint32(4 * (y * 100 + x));
          expect(pixel(50, 50), 0xffffffff, reason: kind.name);
          expect(pixel(10, 10), 0xffffffff, reason: kind.name);
          // The backends use different kernels, so check a region rather
          // than requiring a particular shadow intensity at one pixel.
          final below = [for (int y = 70; y < 82; y += 1) pixel(50, y)];
          if (shadow == black) {
            expect(below, contains(isNot(0xffffffff)), reason: kind.name);
          } else {
            expect(below, everyElement(0xffffffff), reason: kind.name);
          }
        }
      }
    },
  );
}
