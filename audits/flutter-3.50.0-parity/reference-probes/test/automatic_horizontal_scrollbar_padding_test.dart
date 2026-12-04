import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('horizontal desktop thumb follows direction and live padding', (
    tester,
  ) async {
    final boundary = GlobalKey();
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    Widget scene(EdgeInsets padding, TextDirection direction) => Directionality(
      textDirection: direction,
      child: Align(
        alignment: Alignment.topLeft,
        child: RepaintBoundary(
          key: boundary,
          child: SizedBox(
            width: 96,
            height: 80,
            child: MediaQuery(
              data: MediaQueryData(size: const Size(96, 80), padding: padding),
              child: ScrollConfiguration(
                behavior: const ScrollBehavior(),
                child: CustomScrollView(
                  controller: scroll,
                  scrollDirection: Axis.horizontal,
                  slivers: const [
                    SliverToBoxAdapter(
                      child: SizedBox(
                        width: 480,
                        child: ColoredBox(color: Color(0xffff0000)),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );

    const insets = EdgeInsets.fromLTRB(8, 4, 12, 6);
    await tester.pumpWidget(scene(insets, TextDirection.ltr));
    scroll.jumpTo(96);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(scroll.offset, 96);

    Future<void> expectThumb(int edge, int top) async {
      final render =
          boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final active = await tester.runAsync(() async {
        final image = await render.toImage();
        try {
          return await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          );
        } finally {
          image.dispose();
        }
      });
      for (var y = 0; y < 80; y++) {
        for (var x = 0; x < 96; x++) {
          final expected = switch ((x, y >= top && y < top + 6)) {
            (final x, true) when x == edge || x == edge + 18 => 0xf22626ff,
            (final x, true) when x > edge && x < edge + 18 => 0xe44b4bff,
            _ => 0xff0000ff,
          };
          final actual = active!.getUint32((y * 96 + x) * 4);
          if (actual != expected) {
            fail(
              'pixel ($x,$y): ${actual.toRadixString(16)} != ${expected.toRadixString(16)}',
            );
          }
        }
      }
    }

    await expectThumb(22, 68);
    await tester.pumpWidget(scene(insets, TextDirection.rtl));
    expect(scroll.offset, 96);
    // The painter receives the new horizontal axis metrics on the next frame.
    await expectThumb(22, 68);
    await tester.pump();
    await expectThumb(51, 68);
    await tester.pumpWidget(
      scene(const EdgeInsets.fromLTRB(12, 7, 8, 9), TextDirection.rtl),
    );
    expect(scroll.offset, 96);
    await expectThumb(55, 65);

    Future<void> dragAt(double y) async {
      final drag = await tester.startGesture(
        Offset(62, y),
        kind: ui.PointerDeviceKind.mouse,
      );
      await drag.moveBy(const Offset(-14.5, 0));
      await tester.pump();
      await drag.up();
      await tester.pump();
    }

    await dragAt(79);
    expect(scroll.offset, 96);
    await dragAt(68);
    expect(scroll.offset, moreOrLessEquals(192, epsilon: 0.0001));
  }, variant: const TargetPlatformVariant({TargetPlatform.linux}));
}
