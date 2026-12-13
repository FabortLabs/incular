import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a portal paints after its own entry but not above a later entry',
    (tester) async {
      final controller = OverlayPortalController()..show();
      final boundaryKey = GlobalKey();
      final hits = <String>[];
      const popupColor = Color(0xffc035a1);
      const laterColor = Color(0xff14c8d2);
      Widget tile(String id, Color color) {
        return Listener(
          behavior: HitTestBehavior.opaque,
          onPointerDown: (_) => hits.add(id),
          child: ColoredBox(
            color: color,
            child: const SizedBox.square(dimension: 20),
          ),
        );
      }

      final earlier = OverlayEntry(
        builder: (_) => OverlayPortal.overlayChildLayoutBuilder(
          controller: controller,
          child: const SizedBox.shrink(),
          overlayChildBuilder: (_, _) => Stack(
            children: [
              Positioned(left: 70, top: 70, child: tile('popup', popupColor)),
            ],
          ),
        ),
      );
      final later = OverlayEntry(
        builder: (_) =>
            Positioned(left: 80, top: 70, child: tile('later', laterColor)),
      );
      bool removed = false;
      addTearDown(() {
        earlier.remove();
        earlier.dispose();
        if (!removed) {
          later.remove();
        }
        later.dispose();
      });
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox.square(
              dimension: 100,
              child: RepaintBoundary(
                key: boundaryKey,
                child: Overlay(initialEntries: [earlier, later]),
              ),
            ),
          ),
        ),
      );
      Future<List<int>> read() async {
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(boundaryKey),
        );
        return (await tester.runAsync(() async {
          final image = await boundary.toImage(pixelRatio: 1);
          try {
            final bytes = (await image.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            ))!;
            int get(int x) => bytes.getUint32((75 * image.width + x) * 4);
            return [get(75), get(85)];
          } finally {
            image.dispose();
          }
        }))!;
      }

      expect(await read(), [0xc035a1ff, 0x14c8d2ff]);
      await tester.tapAt(const Offset(75, 75));
      await tester.tapAt(const Offset(85, 75));
      expect(hits, ['popup', 'later']);

      controller.show();
      await tester.pump();
      expect(await read(), [0xc035a1ff, 0x14c8d2ff]);
      await tester.tapAt(const Offset(85, 75));
      expect(hits, ['popup', 'later', 'later']);

      later.remove();
      removed = true;
      await tester.pump();
      expect(await read(), [0xc035a1ff, 0xc035a1ff]);
      await tester.tapAt(const Offset(85, 75));
      expect(hits, ['popup', 'later', 'later', 'popup']);
    },
  );
}
