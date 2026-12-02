import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'fractional snapshot stays sharp at DPR two and a translated origin',
    (WidgetTester tester) async {
      addTearDown(tester.view.reset);
      tester.view
        ..physicalSize = const Size(20, 20)
        ..devicePixelRatio = 2;
      final controller = SnapshotController();
      addTearDown(controller.dispose);
      final key = GlobalKey();

      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: MediaQuery.fromView(
            view: tester.view,
            child: ColoredBox(
              color: const Color(0xFF000000),
              child: Padding(
                padding: const EdgeInsets.only(
                  left: 1,
                  top: 1,
                  right: 0.8,
                  bottom: 0.8,
                ),
                child: SnapshotWidget(
                  controller: controller,
                  child: const Padding(
                    padding: EdgeInsets.only(right: 0.2, bottom: 0.2),
                    child: ColoredBox(
                      color: Color(0xFF0000FF),
                      child: SizedBox.expand(),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );

      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      final live = boundary.toImageSync(pixelRatio: 2);
      addTearDown(live.dispose);
      controller.allowSnapshotting = true;
      await tester.pump();
      final frozen = boundary.toImageSync(pixelRatio: 2);
      addTearDown(frozen.dispose);
      expect((frozen.width, frozen.height), (20, 20));

      await tester.runAsync(() async {
        final liveBytes = (await live.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        ))!;
        final frozenBytes = (await frozen.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        ))!;
        expect(
          frozenBytes.buffer.asUint8List(),
          liveBytes.buffer.asUint8List(),
        );
        final pixels = frozenBytes.buffer.asUint8List();
        for (var y = 0; y < 20; y++) {
          for (var x = 0; x < 20; x++) {
            final offset = (y * 20 + x) * 4;
            final blue = x >= 2 && x < 18 && y >= 2 && y < 18;
            expect(pixels.sublist(offset, offset + 4), <int>[
              0,
              0,
              blue ? 255 : 0,
              255,
            ]);
          }
        }
      });
    },
  );
}
