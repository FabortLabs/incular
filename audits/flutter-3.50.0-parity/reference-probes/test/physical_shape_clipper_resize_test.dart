import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A physical shape reapplies its clipper to the current child size',
    (tester) async {
      const outline = ShapeBorderClipper(shape: CircleBorder());
      const blue = Color(0xff0000ff);
      const green = Color(0xff00ff00);
      final view = ValueNotifier(const Size(100, 40));
      final surfaceKey = GlobalKey();
      final captureKey = GlobalKey();
      final childKey = GlobalKey();
      addTearDown(view.dispose);
      await tester.pumpWidget(
        Center(
          child: ValueListenableBuilder<Size>(
            valueListenable: view,
            builder: (_, size, child) =>
                SizedBox.fromSize(size: size, child: child),
            child: RepaintBoundary(
              key: captureKey,
              child: PhysicalShape(
                key: surfaceKey,
                clipper: outline,
                color: blue,
                shadowColor: green,
                clipBehavior: Clip.hardEdge,
                child: SizedBox.expand(key: childKey),
              ),
            ),
          ),
        ),
      );
      final surface = tester.renderObject<RenderPhysicalShape>(
        find.byKey(surfaceKey),
      );
      final child = tester.renderObject(find.byKey(childKey));
      expect(surface.clipper, same(outline));
      expect(surface.color, blue);
      expect(surface.shadowColor, green);
      expect(surface.elevation, 0);

      Future<List<int>> pixel(int x, int y) async {
        final capture = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(captureKey),
        );
        return (await tester.runAsync(() async {
          final image = await capture.toImage();
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          final offset = (y * image.width + x) * 4;
          final result = [
            for (int i = 0; i < 4; i++) data.getUint8(offset + i),
          ];
          image.dispose();
          return result;
        }))!;
      }

      expect(
        outline.getClip(surface.size).getBounds(),
        const Rect.fromLTWH(30, 0, 40, 40),
      );
      expect(await pixel(35, 20), [0, 0, 255, 255]);
      expect(await pixel(20, 20), [0, 0, 0, 0]);

      view.value = const Size(40, 100);
      await tester.pump();
      expect(tester.renderObject(find.byKey(surfaceKey)), same(surface));
      expect(tester.renderObject(find.byKey(childKey)), same(child));
      expect(surface.clipper, same(outline));
      expect(
        outline.getClip(surface.size).getBounds(),
        const Rect.fromLTWH(0, 30, 40, 40),
      );
      expect(await pixel(20, 35), [0, 0, 255, 255]);
      expect(await pixel(20, 20), [0, 0, 0, 0]);
    },
  );
}
