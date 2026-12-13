import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'the legacy physical layer switch does not alter shadows or clips',
    (WidgetTester tester) async {
      final previous = debugDisablePhysicalShapeLayers;
      addTearDown(() => debugDisablePhysicalShapeLayers = previous);
      final boundaryKey = GlobalKey();

      Future<Uint8List> capture(bool custom, bool bypass) async {
        debugDisablePhysicalShapeLayers = bypass;
        final Widget child = const ColoredBox(color: Color(0xFFFF0000));
        final Widget physical = custom
            ? PhysicalShape(
                key: UniqueKey(),
                clipper: const ShapeBorderClipper(shape: CircleBorder()),
                clipBehavior: Clip.antiAlias,
                elevation: 8,
                color: const Color(0xFF0000FF),
                child: child,
              )
            : PhysicalModel(
                key: UniqueKey(),
                shape: BoxShape.circle,
                clipBehavior: Clip.antiAlias,
                elevation: 8,
                color: const Color(0xFF0000FF),
                child: child,
              );
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: RepaintBoundary(
                key: boundaryKey,
                child: ColoredBox(
                  color: const Color(0xFFFFFFFF),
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
            boundaryKey.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        return (await tester.runAsync(() async {
          final image = await boundary.toImage();
          try {
            expect((image.width, image.height), (100, 100));
            return (await image.toByteData())!.buffer.asUint8List();
          } finally {
            image.dispose();
          }
        }))!;
      }

      int pixelAt(Uint8List rgba, int x, int y) =>
          ByteData.sublistView(rgba).getUint32((y * 100 + x) * 4);

      for (final custom in <bool>[false, true]) {
        final normal = await capture(custom, false);
        expect(pixelAt(normal, 50, 50), 0xFF0000FF); // Red child.
        // The unclipped child would paint this square corner red.
        expect(pixelAt(normal, 31, 31), isNot(0xFF0000FF));
        // A sample outside the square detects a real shadow over white.
        expect([
          for (var y = 70; y < 85; y++) pixelAt(normal, 50, y),
        ], contains(isNot(0xFFFFFFFF)));
        for (final bypass in <bool>[true, false]) {
          final next = await capture(custom, bypass);
          expect(next, orderedEquals(normal));
        }
      }
    },
  );
}
