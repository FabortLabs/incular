import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('9 px rows keep exact edges after a 30-million-pixel seek', (
    WidgetTester tester,
  ) async {
    final boundary = GlobalKey();
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    final calls = <int>[];
    Widget view(double height) => Directionality(
      textDirection: TextDirection.ltr,
      child: Align(
        alignment: Alignment.topLeft,
        child: RepaintBoundary(
          key: boundary,
          child: SizedBox(
            width: 80,
            height: height,
            child: CustomScrollView(
              controller: scroll,
              cacheExtent: 0,
              slivers: [
                SliverFixedExtentList.builder(
                  itemExtent: 9,
                  itemCount: 4000000,
                  itemBuilder: (context, index) {
                    calls.add(index);
                    return ColoredBox(
                      key: ValueKey(index),
                      color: index.isEven
                          ? const Color(0xffff0000)
                          : const Color(0xff0000ff),
                    );
                  },
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pumpWidget(view(96));
    Future<void> checkPixels(int position, [int height = 96]) async {
      final render =
          boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final pixels = await tester.runAsync(() async {
        final image = await render.toImage();
        try {
          expect((image.width, image.height), (80, height));
          return await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          );
        } finally {
          image.dispose();
        }
      });
      final data = pixels!;
      for (var y = 0; y < height; y++) {
        final expected = ((position + y) ~/ 9).isEven ? 0xff0000ff : 0x0000ffff;
        for (var x = 0; x < 80; x++) {
          final actual = data.getUint32((y * 80 + x) * 4);
          if (actual != expected) {
            fail(
              'position $position at ($x, $y): ${actual.toRadixString(16)} != ${expected.toRadixString(16)}',
            );
          }
        }
      }
    }

    expect(calls, List.generate(11, (i) => i));
    await checkPixels(0);
    calls.clear();
    scroll.jumpTo(30000012);
    await tester.pump();
    expect(scroll.offset, 30000012);
    expect(calls, List.generate(12, (i) => 3333334 + i));
    for (final (position, firstY) in [(30000012.0, -6.0), (30000014.0, -8.0)]) {
      if (position != scroll.offset) {
        calls.clear();
        scroll.jumpTo(position);
        await tester.pump();
        expect(calls, isEmpty);
      }
      for (var i = 0; i < 12; i++) {
        final item = find.byKey(ValueKey(3333334 + i));
        expect(tester.getRect(item), Rect.fromLTWH(0, i * 9 + firstY, 80, 9));
      }
      final path = tester.hitTestOnBinding(Offset(40, firstY + 9.5)).path;
      expect(
        path.any(
          (entry) =>
              entry.target ==
              tester.renderObject(find.byKey(const ValueKey(3333335))),
        ),
        isTrue,
      );
      await checkPixels(position.toInt());
    }
    scroll.jumpTo(0);
    await tester.pump();
    await checkPixels(0);
    for (final position in [16777214, 16777216]) {
      scroll.jumpTo(position.toDouble());
      await tester.pump();
      await checkPixels(position);
    }
    await tester.pumpWidget(view(93));
    scroll.jumpTo(30000004);
    await tester.pump();
    final last = find.byKey(const ValueKey(3333344));
    expect(tester.getRect(last), const Rect.fromLTWH(0, 92, 80, 9));
    await checkPixels(30000004, 93);
  });
}
