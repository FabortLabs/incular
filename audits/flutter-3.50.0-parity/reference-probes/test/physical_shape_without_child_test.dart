import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A physical shape with no child retains its box but draws nothing',
    (tester) async {
      final shown = ValueNotifier(false);
      addTearDown(shown.dispose);
      final boundaryKey = GlobalKey();
      final shapeKey = GlobalKey();
      await tester.pumpWidget(
        Center(
          child: SizedBox(
            width: 60,
            height: 40,
            child: RepaintBoundary(
              key: boundaryKey,
              child: ValueListenableBuilder<bool>(
                valueListenable: shown,
                builder: (_, active, _) => PhysicalShape(
                  key: shapeKey,
                  clipper: const ShapeBorderClipper(shape: CircleBorder()),
                  color: const Color(0xff0000ff),
                  elevation: 4,
                  child: active ? const SizedBox.expand() : null,
                ),
              ),
            ),
          ),
        ),
      );
      final shape = tester.renderObject<RenderPhysicalShape>(
        find.byKey(shapeKey),
      );
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundaryKey),
      );

      Future<List<int>> pixels() async {
        return (await tester.runAsync(() async {
          final image = await boundary.toImage();
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          final pixels = List<int>.from(data.buffer.asUint8List());
          image.dispose();
          return pixels;
        }))!;
      }

      for (final child in [false, true, false]) {
        shown.value = child;
        await tester.pump();
        expect(tester.renderObject(find.byKey(shapeKey)), same(shape));
        expect(shape.size, const Size(60, 40));
        final rgba = await pixels();
        if (!child) {
          expect(rgba, everyElement(0));
        } else {
          const mid = (20 * 60 + 30) * 4;
          expect(rgba.sublist(mid, mid + 4), [0, 0, 255, 255]);
        }
      }
    },
  );
}
