import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('desktop automatic scrollbar paints no ink before scrolling', (
    WidgetTester tester,
  ) async {
    final boundary = GlobalKey();
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    Widget view(TextDirection direction) => Directionality(
      textDirection: direction,
      child: Align(
        alignment: Alignment.topLeft,
        child: RepaintBoundary(
          key: boundary,
          child: SizedBox(
            width: 80,
            height: 96,
            child: ScrollConfiguration(
              behavior: const ScrollBehavior(),
              child: CustomScrollView(
                controller: scroll,
                slivers: const [
                  SliverToBoxAdapter(
                    child: SizedBox(
                      height: 480,
                      child: ColoredBox(color: Color(0xffff0000)),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpWidget(view(TextDirection.ltr));
    final mounted = find.byType(CustomScrollView).evaluate().single;
    Future<ByteData> capturePixels() async {
      final render =
          boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final pixels = await tester.runAsync(() async {
        final image = await render.toImage();
        try {
          return await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          );
        } finally {
          image.dispose();
        }
      });
      return pixels!;
    }

    Future<int> changedPixels() async {
      var changed = 0;
      final data = await capturePixels();
      for (var i = 0; i < 80 * 96; i++) {
        if (data.getUint32(i * 4) != 0xff0000ff) {
          changed++;
        }
      }
      return changed;
    }

    expect(find.byType(RawScrollbar), findsOneWidget);
    expect(await changedPixels(), 0);
    for (final ms in [16, 200, 500]) {
      await tester.pump(Duration(milliseconds: ms));
      expect(scroll.offset, 0);
      expect(await changedPixels(), 0);
    }
    scroll.jumpTo(20);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(scroll.offset, 20);
    Future<void> expectThumb({required bool left}) async {
      final active = await capturePixels();
      for (var y = 0; y < 96; y++) {
        for (var x = 0; x < 80; x++) {
          final inThumb = left ? x < 6 : x >= 74;
          final expected = inThumb && y >= 4 && y < 23
              ? 0xe44b4bff
              : inThumb && y == 23
              ? 0xfa0f0fff
              : 0xff0000ff;
          final pixel = active.getUint32((y * 80 + x) * 4);
          if (pixel != expected) {
            fail(
              'at ($x, $y): ${pixel.toRadixString(16)} != ${expected.toRadixString(16)}',
            );
          }
        }
      }
    }

    await expectThumb(left: false);
    await tester.pumpWidget(view(TextDirection.rtl));
    expect(find.byType(CustomScrollView).evaluate().single, same(mounted));
    expect(scroll.offset, 20);
    await expectThumb(left: true);
    await tester.pump(const Duration(seconds: 2));
    await tester.pump(const Duration(milliseconds: 400));
    expect(await changedPixels(), 0);
  }, variant: const TargetPlatformVariant({TargetPlatform.linux}));
}
