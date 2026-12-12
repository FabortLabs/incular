// A broad uniform stripe isolates the sigma-3 axis even when the other
// axis also blurs with a much larger kernel.
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A wide blur on one axis does not replace the other kernel', (
    WidgetTester tester,
  ) async {
    final expected = <int>[
      ...List.filled(20, 0),
      1,
      4,
      10,
      20,
      35,
      57,
      83,
      112,
      142,
      168,
      188,
      199,
      199,
      188,
      168,
      142,
      112,
      83,
      57,
      35,
      20,
      10,
      4,
      1,
      ...List.filled(20, 0),
    ];
    final key = GlobalKey();
    for (final narrowX in [true, false]) {
      final size = narrowX ? const Size(64, 176) : const Size(176, 64);
      for (final broadSigma in [0.0, 16.0]) {
        final filter = ui.ImageFilter.blur(
          sigmaX: narrowX ? 3.0 : broadSigma,
          sigmaY: narrowX ? broadSigma : 3.0,
        );
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox.fromSize(
                size: size,
                child: RepaintBoundary(
                  key: key,
                  child: ImageFiltered(
                    imageFilter: filter,
                    child: Stack(
                      children: [
                        Positioned(
                          left: narrowX ? 28 : 0,
                          top: narrowX ? 0 : 28,
                          width: narrowX ? 8 : 176,
                          height: narrowX ? 176 : 8,
                          child: const ColoredBox(color: Color(0xffffffff)),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.runAsync(() async {
          final boundary =
              key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
          final picture = await boundary.toImage();
          try {
            final data = await picture.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            );
            final samples = <int>[
              for (var i = 0; i < 64; i++)
                data!.getUint8(
                  4 *
                          ((narrowX ? 88 : i) * picture.width +
                              (narrowX ? i : 88)) +
                      3,
                ),
            ];
            expect(
              samples,
              expected,
              reason: 'narrowX=$narrowX, broad=$broadSigma',
            );
          } finally {
            picture.dispose();
          }
        });
      }
    }
  });
}
