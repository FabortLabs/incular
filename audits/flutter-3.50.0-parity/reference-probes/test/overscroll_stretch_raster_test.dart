// Capture actual pinned Flutter frames, independently of the Skia Gold service.
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Physical stretch raster through LTR, RTL and reverse ports', (
    WidgetTester tester,
  ) async {
    final destination = Platform.environment['INCULAR_STRETCH_GOLDEN_DIR'];
    if (destination != null) Directory(destination).createSync(recursive: true);
    for (final (name, horizontal, reverse, rtl) in [
      ('v', false, false, false),
      ('vr', false, true, false),
      ('h', true, false, false),
      ('hr', true, true, false),
      ('hrrtl', true, true, true),
      ('hrtl', true, false, true),
    ]) {
      final scroll = ScrollController();
      final boundary = GlobalKey();
      final axis = horizontal ? Axis.horizontal : Axis.vertical;
      final farStart = reverse != (horizontal && rtl);
      final direction = horizontal
          ? (farStart ? AxisDirection.left : AxisDirection.right)
          : (farStart ? AxisDirection.up : AxisDirection.down);
      await tester.pumpWidget(
        Directionality(
          textDirection: rtl ? TextDirection.rtl : TextDirection.ltr,
          child: MediaQuery(
            data: const MediaQueryData(size: Size(800, 600)),
            child: ScrollConfiguration(
              behavior: const ScrollBehavior().copyWith(overscroll: false),
              child: RepaintBoundary(
                key: boundary,
                child: StretchingOverscrollIndicator(
                  axisDirection: direction,
                  child: CustomScrollView(
                    scrollDirection: axis,
                    reverse: reverse,
                    controller: scroll,
                    slivers: [
                      for (final color in const [
                        Color(0xd0ff0000),
                        Color(0xffffff00),
                        Color(0xff6200ea),
                      ])
                        SliverToBoxAdapter(
                          child: ColoredBox(
                            color: color,
                            child: const SizedBox(width: 300, height: 250),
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

      Future<void> capture(String phase) async {
        final repaint = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(boundary),
        );
        await tester.runAsync(() async {
          final image = await repaint.toImage();
          try {
            expect((image.width, image.height), (800, 600));
            final data = await image.toByteData(format: ui.ImageByteFormat.png);
            expect(data, isNotNull);
            final Uint8List bytes = data!.buffer.asUint8List();
            if (destination != null) {
              File('$destination/${name}_$phase.png').writeAsBytesSync(bytes);
            }
          } finally {
            image.dispose();
          }
        });
      }

      for (final end in [false, true]) {
        final phase = end ? 'end' : 'start';
        if (end) {
          scroll.jumpTo(scroll.position.maxScrollExtent);
          await tester.pumpAndSettle();
        }
        await capture('${phase}_rest');
        final farEdge = farStart != end;
        final amount = farEdge ? -200.0 : 200.0;
        final gesture = await tester.startGesture(const Offset(400, 300));
        await gesture.moveBy(
          horizontal ? Offset(amount, 0) : Offset(0, amount),
        );
        await tester.pumpAndSettle();
        expect(
          tester
              .widget<StretchEffect>(find.byType(StretchEffect))
              .stretchStrength
              .sign,
          farEdge ? -1.0 : 1.0,
        );
        await capture('${phase}_pull');
        await gesture.up();
        await tester.pumpAndSettle();
      }
      await tester.pumpWidget(const SizedBox());
      scroll.dispose();
    }
  });
}
