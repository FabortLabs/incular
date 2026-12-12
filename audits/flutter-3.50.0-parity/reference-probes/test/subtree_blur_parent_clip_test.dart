import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A clipped subtree blur reads its child outside the parent clip', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
    for (final mode in <ui.TileMode>[ui.TileMode.decal, ui.TileMode.clamp]) {
      await tester.pumpWidget(
        Center(
          child: RepaintBoundary(
            key: key,
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: SizedBox.square(
                dimension: 24,
                child: Stack(
                  children: <Widget>[
                    Positioned(
                      left: 10,
                      top: 10,
                      width: 10,
                      height: 10,
                      child: ClipRect(
                        child: Stack(
                          clipBehavior: Clip.none,
                          children: <Widget>[
                            Positioned(
                              left: -2,
                              top: 2,
                              width: 2,
                              height: 6,
                              child: ImageFiltered(
                                imageFilter: ui.ImageFilter.blur(
                                  sigmaX: 1,
                                  sigmaY: 0,
                                  tileMode: mode,
                                ),
                                child: const ColoredBox(color: Color(0xffff0000)),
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
      final boundary = key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      await tester.runAsync(() async {
        final image = await boundary.toImage();
        final data = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
        final alphas = <int>[for (var x = 7; x <= 14; x++) data.getUint8((14 * 24 + x) * 4 + 3)];
        expect(
          alphas,
          mode == ui.TileMode.decal
              ? <int>[0, 0, 0, 75, 15, 1, 0, 0]
              : <int>[0, 0, 0, 255, 255, 255, 0, 0],
        );
        image.dispose();
      });
    }
  });
}
