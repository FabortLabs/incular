import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'explicit scrollbar respects nearest media padding unless overridden',
    (WidgetTester tester) async {
      final boundary = GlobalKey();
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      Widget scene(
        EdgeInsets padding,
        TextDirection direction, [
        EdgeInsets? override,
      ]) => Directionality(
        textDirection: direction,
        child: Align(
          alignment: Alignment.topLeft,
          child: RepaintBoundary(
            key: boundary,
            child: SizedBox(
              width: 80,
              height: 96,
              child: MediaQuery(
                data: MediaQueryData(
                  size: const Size(80, 96),
                  padding: padding,
                ),
                child: RawScrollbar(
                  controller: scroll,
                  padding: override,
                  child: ScrollConfiguration(
                    behavior: const ScrollBehavior().copyWith(
                      scrollbars: false,
                    ),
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
          ),
        ),
      );
      const insets = EdgeInsets.fromLTRB(4, 8, 6, 12);
      await tester.pumpWidget(scene(insets, TextDirection.ltr));
      scroll.jumpTo(192);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(scroll.offset, 192);
      Future<ByteData> capture() async {
        final render =
            boundary.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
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
        return active!;
      }

      Future<void> expectThumb(int left, int top) async {
        final active = await capture();
        for (var y = 0; y < 96; y++) {
          for (var x = 0; x < 80; x++) {
            final expected =
                x >= left && x < left + 6 && y >= top && y < top + 18
                ? 0xe44b4bff
                : 0xff0000ff;
            final pixel = active.getUint32((y * 80 + x) * 4);
            if (pixel != expected) {
              fail(
                'pixel ($x,$y): ${pixel.toRadixString(16)} != ${expected.toRadixString(16)}',
              );
            }
          }
        }
      }

      await expectThumb(68, 37);
      await tester.pumpWidget(
        scene(const EdgeInsets.fromLTRB(7, 12, 2, 8), TextDirection.rtl),
      );
      expect(scroll.offset, 192);
      await expectThumb(7, 41);
      await tester.pumpWidget(
        scene(
          const EdgeInsets.fromLTRB(7, 12, 2, 8),
          TextDirection.rtl,
          EdgeInsets.zero,
        ),
      );
      final unpadded = await capture();
      expect(unpadded.getUint32((48 * 80 + 1) * 4), 0xe44b4bff);
      expect(unpadded.getUint32((48 * 80 + 8) * 4), 0xff0000ff);
    },
    variant: const TargetPlatformVariant({TargetPlatform.linux}),
  );
}
