import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final colored in [true, false]) {
    for (final constrained in [false, true]) {
      testWidgets(
        'shrink-wrap raster clipping, constrained=$constrained, colored=$colored',
        (tester) async {
          final boundary = GlobalKey();
          final controller = ScrollController();
          final captureDir =
              Platform.environment['INCULAR_VIEWPORT_CAPTURE_DIR'];
          addTearDown(controller.dispose);

          Widget sibling() => const Opacity(
            opacity: 0.5,
            child: SizedBox(
              width: 800,
              height: 100,
              child: ColoredBox(color: Color(0xFF00B0FF)),
            ),
          );
          final list = ListView.builder(
            controller: controller,
            shrinkWrap: true,
            physics: const BouncingScrollPhysics(
              parent: AlwaysScrollableScrollPhysics(),
            ),
            itemExtent: colored ? 14 : null,
            itemCount: 10,
            itemBuilder: (context, index) => colored
                ? ColoredBox(
                    color: index.isEven
                        ? const Color(0xFFFFCC00)
                        : const Color(0xFF6600CC),
                  )
                : Text('Item $index'),
          );
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: MediaQuery(
                data: const MediaQueryData(),
                child: RepaintBoundary(
                  key: boundary,
                  child: ColoredBox(
                    color: const Color(0xFF000000),
                    child: Column(
                      children: [
                        sibling(),
                        Container(
                          height: constrained ? 150 : null,
                          color: const Color(0xFFF44336),
                          child: list,
                        ),
                        sibling(),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          );
          Future<void> capture(String stage) async {
            if (captureDir == null) return;
            final render =
                boundary.currentContext!.findRenderObject()!
                    as RenderRepaintBoundary;
            final image = await render.toImage();
            try {
              expect([image.width, image.height], [800, 600]);
              final bytes = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              final layout = constrained ? 'constrained' : 'unbounded';
              final stem = colored ? layout : 'text-$layout';
              File('$captureDir/$stem-$stage.rgba').writeAsBytesSync(
                bytes.buffer.asUint8List(
                  bytes.offsetInBytes,
                  bytes.lengthInBytes,
                ),
              );
            } finally {
              image.dispose();
            }
          }

          expect(controller.offset, 0);
          if (!colored) {
            expect(tester.getTopLeft(find.text('Item 0')).dy, 100);
            expect(tester.getTopLeft(find.text('Item 9')).dy, 226);
          }
          await tester.runAsync(() => capture('initial'));
          final gesture = await tester.startGesture(const Offset(400, 107));
          await gesture.moveBy(const Offset(0, 100));
          await tester.pump();
          expect(controller.offset, -100);
          if (!colored) {
            expect(tester.getTopLeft(find.text('Item 0')).dy, 200);
          }
          await tester.runAsync(() => capture('held'));
          await gesture.up();
          await tester.pumpAndSettle();
          expect(controller.offset, 0);
          if (!colored) {
            expect(tester.getTopLeft(find.text('Item 0')).dy, 100);
            expect(tester.getTopLeft(find.text('Item 9')).dy, 226);
          }
          await tester.runAsync(() => capture('settled'));
        },
      );
    }
  }
}
