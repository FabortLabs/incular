import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'retargeting a popup changes the host that clips and receives its paint',
    (tester) async {
      final controller = OverlayPortalController()..show();
      final target = ValueNotifier(OverlayChildLocation.nearestOverlay);
      final boundaryKey = GlobalKey();
      const ink = Color(0xffc035a1);
      int downs = 0;
      final innerEntry = OverlayEntry(
        builder: (context) => Center(
          child: ValueListenableBuilder(
            valueListenable: target,
            builder: (context, location, child) =>
                OverlayPortal.overlayChildLayoutBuilder(
                  controller: controller,
                  overlayLocation: location,
                  child: child,
                  overlayChildBuilder: (context, info) {
                    final side = info.overlaySize.width;
                    return Stack(
                      children: [
                        Positioned(
                          left: side - 30,
                          top: side > 150 ? 80 : 10,
                          child: Listener(
                            onPointerDown: (_) => downs++,
                            behavior: HitTestBehavior.opaque,
                            child: const ColoredBox(
                              color: ink,
                              child: SizedBox(width: 20, height: 10),
                            ),
                          ),
                        ),
                      ],
                    );
                  },
                ),
            child: const SizedBox.square(dimension: 40),
          ),
        ),
      );
      final outerEntry = OverlayEntry(
        builder: (_) => Center(
          child: SizedBox.square(
            dimension: 100,
            child: Overlay(initialEntries: [innerEntry]),
          ),
        ),
      );
      addTearDown(() {
        innerEntry.remove();
        innerEntry.dispose();
        outerEntry.remove();
        outerEntry.dispose();
        target.dispose();
      });
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox.square(
              dimension: 240,
              child: RepaintBoundary(
                key: boundaryKey,
                child: Overlay(initialEntries: [outerEntry]),
              ),
            ),
          ),
        ),
      );

      Future<List<int>> pixels() async {
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(boundaryKey),
        );
        return (await tester.runAsync(() async {
          final image = await boundary.toImage(pixelRatio: 1);
          try {
            final bytes = (await image.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            ))!;
            int get(int x) => bytes.getUint32((85 * image.width + x) * 4);
            return [get(145), get(215)];
          } finally {
            image.dispose();
          }
        }))!;
      }

      expect(await pixels(), [0xc035a1ff, 0]);
      await tester.tapAt(const Offset(145, 85));
      expect(downs, 1);

      target.value = OverlayChildLocation.rootOverlay;
      await tester.pump();
      expect(await pixels(), [0, 0xc035a1ff]);
      await tester.tapAt(const Offset(145, 85));
      expect(downs, 1);
      await tester.tapAt(const Offset(215, 85));
      expect(downs, 2);
    },
  );

  testWidgets('the owning Overlay clips overflow from its portal', (
    tester,
  ) async {
    final controller = OverlayPortalController()..show();
    final clip = ValueNotifier(Clip.hardEdge);
    final boundaryKey = GlobalKey();
    final entry = OverlayEntry(
      builder: (_) => Center(
        child: OverlayPortal.overlayChildLayoutBuilder(
          controller: controller,
          child: const SizedBox.square(dimension: 20),
          overlayChildBuilder: (_, _) => const Stack(
            clipBehavior: Clip.none,
            children: [
              Positioned(
                left: 90,
                top: 20,
                child: ColoredBox(
                  color: Color(0xffc035a1),
                  child: SizedBox(width: 20, height: 10),
                ),
              ),
            ],
          ),
        ),
      ),
    );
    addTearDown(() {
      entry.remove();
      entry.dispose();
      clip.dispose();
    });
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox.square(
            dimension: 240,
            child: RepaintBoundary(
              key: boundaryKey,
              child: Align(
                alignment: Alignment.topLeft,
                child: SizedBox.square(
                  dimension: 100,
                  child: ValueListenableBuilder(
                    valueListenable: clip,
                    builder: (_, mode, _) =>
                        Overlay(clipBehavior: mode, initialEntries: [entry]),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    Future<List<int>> pixels() async {
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundaryKey),
      );
      return (await tester.runAsync(() async {
        final image = await boundary.toImage(pixelRatio: 1);
        try {
          final bytes = (await image.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          ))!;
          int get(int x) => bytes.getUint32((25 * image.width + x) * 4);
          return [get(95), get(105)];
        } finally {
          image.dispose();
        }
      }))!;
    }

    expect(await pixels(), [0xc035a1ff, 0]);
    clip.value = Clip.none;
    await tester.pump();
    expect(await pixels(), [0xc035a1ff, 0xc035a1ff]);
    clip.value = Clip.hardEdge;
    await tester.pump();
    expect(await pixels(), [0xc035a1ff, 0]);
  });
}
