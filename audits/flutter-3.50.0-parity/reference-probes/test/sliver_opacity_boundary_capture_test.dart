import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final animated in [false, true]) {
    testWidgets(
      'RepaintBoundary captures a dirty transparent ${animated ? 'SliverFadeTransition' : 'SliverOpacity'}',
      (tester) async {
        final alpha = AnimationController(vsync: tester);
        addTearDown(alpha.dispose);
        final key = GlobalKey();
        const leafKey = ValueKey('retained sliver leaf');
        const red = ui.Color(0xffff0000);
        const green = ui.Color(0xff00ff00);
        const blue = ui.Color(0xff0000ff);
        Element? leaf;
        ui.Color? priorColor;
        for (final (value, color) in [
          (0.0, blue),
          (0.0, green),
          (1.0, green),
          (0.0, green),
          (0.0, blue),
          (1.0, blue),
        ]) {
          alpha.value = value;
          if (!animated || color != priorColor) {
            final child = SliverToBoxAdapter(
              child: RepaintBoundary(
                key: leafKey,
                child: SizedBox(height: 20, child: ColoredBox(color: color)),
              ),
            );
            await tester.pumpWidget(
              RepaintBoundary(
                key: key,
                child: Directionality(
                  textDirection: TextDirection.ltr,
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      const ColoredBox(color: red),
                      CustomScrollView(
                        slivers: [
                          if (animated)
                            SliverFadeTransition(opacity: alpha, sliver: child)
                          else
                            SliverOpacity(opacity: value, sliver: child),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
            );
          } else {
            await tester.pump();
          }
          final hiddenEdit = value == 0 && color != priorColor;
          priorColor = color;
          final currentLeaf = find
              .byKey(leafKey, skipOffstage: false)
              .evaluate()
              .single;
          leaf ??= currentLeaf;
          expect(currentLeaf, same(leaf));
          final inner = currentLeaf.renderObject! as RenderRepaintBoundary;
          if (hiddenEdit) {
            expect(inner.debugNeedsPaint, isTrue);
          } else if (value == 1) {
            expect(inner.debugNeedsPaint, isFalse);
          }

          final boundary =
              key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
          final image = (await tester.runAsync(() => boundary.toImage()))!;
          expect((image.width, image.height), (800, 600));
          final pixels = (await tester.runAsync(
            () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
          ))!;
          image.dispose();
          final ink = color == green ? 0x00ff00ff : 0x0000ffff;
          for (var y = 0; y < 600; y++) {
            for (var x = 0; x < 800; x++) {
              final actual = pixels.getUint32((y * 800 + x) * 4);
              if (actual != (value == 1 && y < 20 ? ink : 0xff0000ff)) {
                fail(
                  'alpha=$value tint=$color unexpected pixel ($x, $y): $actual',
                );
              }
            }
          }
        }
      },
    );
  }

  testWidgets(
    'A dirty boundary paints after moving out of a transparent sliver',
    (tester) async {
      final rootKey = GlobalKey();
      final leafKey = GlobalKey();
      final leaf = RepaintBoundary(
        key: leafKey,
        child: const SizedBox(
          height: 20,
          width: 800,
          child: ColoredBox(color: ui.Color(0xff0000ff)),
        ),
      );
      Element? previousLeaf;
      for (final moved in [false, true]) {
        await tester.pumpWidget(
          RepaintBoundary(
            key: rootKey,
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: Stack(
                fit: StackFit.expand,
                children: [
                  const ColoredBox(color: ui.Color(0xffff0000)),
                  if (moved)
                    Align(alignment: Alignment.topCenter, child: leaf)
                  else
                    CustomScrollView(
                      slivers: [
                        SliverOpacity(
                          opacity: 0,
                          sliver: SliverToBoxAdapter(child: leaf),
                        ),
                      ],
                    ),
                ],
              ),
            ),
          ),
        );
        final currentLeaf = leafKey.currentContext! as Element;
        previousLeaf ??= currentLeaf;
        expect(currentLeaf, same(previousLeaf));
        expect(
          (currentLeaf.renderObject! as RenderRepaintBoundary).debugNeedsPaint,
          !moved,
        );
        final root =
            rootKey.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final image = (await tester.runAsync(() => root.toImage()))!;
        final bytes = (await tester.runAsync(
          () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
        ))!;
        image.dispose();
        expect(
          bytes.getUint32((10 * 800 + 400) * 4),
          moved ? 0x0000ffff : 0xff0000ff,
        );
        expect(bytes.getUint32((20 * 800 + 400) * 4), 0xff0000ff);
      }
    },
  );
}
