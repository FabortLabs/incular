import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (description, tightBeforeTransform, transformHitTests) in [
    (
      'manual overlay lays out in its own space and hits in view space',
      false,
      true,
    ),
    (
      'tight ancestor before the transform blocks out-of-bounds hits',
      true,
      true,
    ),
    (
      'an untransformed hit path reaches the popup at its layout position',
      false,
      false,
    ),
  ]) {
    testWidgets(description, (tester) async {
      final controller = OverlayPortalController()..show();
      const key = ValueKey<String>('matrix popup');
      OverlayChildLayoutInfo? observed;
      Offset? localDown;
      final entry = OverlayEntry(
        builder: (context) => Center(
          child: Transform(
            transform: Matrix4.translationValues(0, 0, 123),
            child: OverlayPortal.overlayChildLayoutBuilder(
              controller: controller,
              child: const SizedBox.square(dimension: 10),
              overlayChildBuilder: (context, info) {
                observed = info;
                return Stack(
                  children: <Widget>[
                    Positioned(
                      left: 70,
                      top: 72,
                      child: Listener(
                        key: key,
                        behavior: HitTestBehavior.opaque,
                        onPointerDown: (event) =>
                            localDown = event.localPosition,
                        child: const SizedBox(width: 12, height: 10),
                      ),
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      );
      addTearDown(() {
        entry.remove();
        entry.dispose();
      });
      final overlay = Overlay(initialEntries: <OverlayEntry>[entry]);
      final transform = Transform(
        transform: Matrix4.diagonal3Values(2, 1.5, 1)
          ..setTranslationRaw(20, 10, 0),
        transformHitTests: transformHitTests,
        child: tightBeforeTransform
            ? overlay
            : SizedBox.square(dimension: 100, child: overlay),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: tightBeforeTransform
                ? SizedBox.square(dimension: 100, child: transform)
                : transform,
          ),
        ),
      );

      expect(observed!.overlaySize, const Size.square(100));
      expect(observed!.childSize, const Size.square(10));
      expect(
        observed!.childPaintTransform,
        Matrix4.translationValues(45, 45, 123),
      );
      expect(
        tester.getRect(find.byKey(key)),
        const Rect.fromLTWH(160, 118, 24, 15),
      );
      void expectDown(bool shouldHit) {
        if (shouldHit) {
          expect(localDown!.dx, closeTo(2, 1e-9));
          expect(localDown!.dy, closeTo(2, 1e-9));
        } else {
          expect(localDown, isNull);
        }
        localDown = null;
      }

      await tester.tapAt(const Offset(72, 74));
      expectDown(!transformHitTests);
      await tester.tapAt(const Offset(164, 121));
      expectDown(transformHitTests && !tightBeforeTransform);
    });
  }

  testWidgets(
    'moving a manual overlay moves its popup without rebuilding local layout',
    (tester) async {
      final controller = OverlayPortalController()..show();
      final transform = ValueNotifier(Matrix4.translationValues(10, 20, 0));
      final observed = <OverlayChildLayoutInfo>[];
      var taps = 0;
      final hover = <(String, Offset)>[];
      const key = ValueKey<String>('moving popup');
      final entry = OverlayEntry(
        builder: (_) => Center(
          child: OverlayPortal.overlayChildLayoutBuilder(
            controller: controller,
            child: const SizedBox.square(dimension: 10),
            overlayChildBuilder: (_, info) {
              observed.add(info);
              return Stack(
                children: [
                  Positioned(
                    left: 30,
                    top: 40,
                    child: MouseRegion(
                      onEnter: (event) =>
                          hover.add(('enter', event.localPosition)),
                      onExit: (event) =>
                          hover.add(('exit', event.localPosition)),
                      child: Listener(
                        key: key,
                        behavior: HitTestBehavior.opaque,
                        onPointerDown: (_) => taps++,
                        child: const SizedBox(width: 12, height: 10),
                      ),
                    ),
                  ),
                ],
              );
            },
          ),
        ),
      );
      addTearDown(transform.dispose);
      addTearDown(() {
        entry.remove();
        entry.dispose();
      });
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: ValueListenableBuilder<Matrix4>(
              valueListenable: transform,
              child: SizedBox.square(
                dimension: 100,
                child: Overlay(initialEntries: [entry]),
              ),
              builder: (_, matrix, child) =>
                  Transform(transform: matrix, child: child),
            ),
          ),
        ),
      );
      final popup = find.byKey(key);
      expect(tester.getTopLeft(popup), const Offset(40, 60));
      expect(
        observed.last.childPaintTransform,
        Matrix4.translationValues(45, 45, 0),
      );
      final calls = observed.length;
      transform.value = Matrix4.translationValues(70, 90, 0);
      await tester.pump();
      expect(tester.getTopLeft(popup), const Offset(100, 130));
      expect(observed.length, calls);
      await tester.tapAt(const Offset(42, 62));
      expect(taps, 0);
      await tester.tapAt(const Offset(102, 132));
      expect(taps, 1);

      transform.value = Matrix4.diagonal3Values(0, 0, 1)
        ..setTranslationRaw(70, 90, 0);
      await tester.pump();
      expect(observed.length, calls);
      expect(tester.getSize(popup), const Size(12, 10));
      await tester.tapAt(const Offset(102, 132));
      expect(taps, 1);

      transform.value = Matrix4.translationValues(70, 90, 0);
      await tester.pump();
      expect(observed.length, calls);
      expect(tester.getTopLeft(popup), const Offset(100, 130));
      await tester.tapAt(const Offset(102, 132));
      expect(taps, 2);

      hover.clear();
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      addTearDown(mouse.removePointer);
      await mouse.addPointer(location: const Offset(102, 132));
      await tester.pump();
      expect(hover, [('enter', const Offset(2, 2))]);
      transform.value = Matrix4.translationValues(10, 20, 0);
      await tester.pump();
      expect(hover, [
        ('enter', const Offset(2, 2)),
        ('exit', const Offset(2, 2)),
      ]);
      transform.value = Matrix4.translationValues(70, 90, 0);
      await tester.pump();
      expect(hover, [
        ('enter', const Offset(2, 2)),
        ('exit', const Offset(2, 2)),
        ('enter', const Offset(2, 2)),
      ]);
      expect(observed.length, calls);
    },
  );
}
