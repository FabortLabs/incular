import 'dart:typed_data';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('moving a target ancestor refreshes a follower inside opacity', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
    final link = LayerLink();
    const child = ColoredBox(color: Color(0xFFFFFFFF));

    Future<Uint8List> capture(double x) async {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: RepaintBoundary(
              key: key,
              child: SizedBox(
                width: 100,
                height: 60,
                child: Stack(
                  children: <Widget>[
                    Transform.translate(
                      offset: Offset(x, 17),
                      child: CompositedTransformTarget(
                        link: link,
                        child: const SizedBox.square(dimension: 10),
                      ),
                    ),
                    Positioned.fill(
                      child: Opacity(
                        opacity: 128 / 255,
                        child: Stack(
                          children: <Widget>[
                            const Positioned.fill(
                              child: ColoredBox(color: Color(0xFF000000)),
                            ),
                            CompositedTransformFollower(
                              link: link,
                              showWhenUnlinked: false,
                              child: const SizedBox.square(
                                dimension: 10,
                                child: child,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      return (await tester.runAsync(() async {
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final image = await boundary.toImage();
        try {
          expect((image.width, image.height), (100, 60));
          return (await image.toByteData())!.buffer.asUint8List();
        } finally {
          image.dispose();
        }
      }))!;
    }

    int pixelAt(Uint8List rgba, int x, int y) =>
        ByteData.sublistView(rgba).getUint32((y * 100 + x) * 4);

    final first = await capture(12);
    final moved = await capture(62);
    expect(pixelAt(first, 15, 20), 0x80808080);
    expect(pixelAt(first, 65, 20), 0x00000080);
    expect(pixelAt(moved, 15, 20), 0x00000080);
    expect(pixelAt(moved, 65, 20), 0x80808080);
    expect(await capture(62), orderedEquals(moved));
    expect(await capture(12), orderedEquals(first));
  });
}
