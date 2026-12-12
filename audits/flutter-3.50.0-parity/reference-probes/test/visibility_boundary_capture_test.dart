import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'hidden retained paint does not block a visible boundary capture',
    (WidgetTester tester) async {
      addTearDown(tester.view.reset);
      tester.view
        ..physicalSize = const Size(16, 12)
        ..devicePixelRatio = 1;
      final boundaryKey = GlobalKey();
      final markerKey = GlobalKey();
      Element? original;

      for (final (visible, color) in <(bool, Color)>[
        (true, const Color(0xFFFFFFFF)),
        (false, const Color(0xFFFF0000)),
        (true, const Color(0xFFFF0000)),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: RepaintBoundary(
              key: boundaryKey,
              child: Stack(
                fit: StackFit.expand,
                children: <Widget>[
                  const ColoredBox(color: Color(0xFF000000)),
                  Positioned(
                    left: 5,
                    top: 3,
                    width: 4,
                    height: 3,
                    child: Visibility(
                      visible: visible,
                      maintainState: true,
                      maintainAnimation: true,
                      maintainSize: true,
                      child: ColoredBox(key: markerKey, color: color),
                    ),
                  ),
                ],
              ),
            ),
          ),
        );

        final current = tester.element(
          find.byKey(markerKey, skipOffstage: false),
        );
        original ??= current;
        expect(current, same(original));
        expect(
          tester.getSize(find.byKey(markerKey, skipOffstage: false)),
          const Size(4, 3),
        );
        final render = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(boundaryKey),
        );
        final captured = render.toImageSync();
        addTearDown(captured.dispose);
        expect((captured.width, captured.height), (16, 12));
        await tester.runAsync(() async {
          final bytes = (await captured.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          ))!;
          final pixels = bytes.buffer.asUint8List();
          for (var y = 0; y < 12; y++) {
            for (var x = 0; x < 16; x++) {
              final inside = visible && x >= 5 && x < 9 && y >= 3 && y < 6;
              final expected = inside
                  ? color == const Color(0xFFFFFFFF)
                        ? <int>[255, 255, 255, 255]
                        : <int>[255, 0, 0, 255]
                  : <int>[0, 0, 0, 255];
              final index = (y * 16 + x) * 4;
              expect(pixels.sublist(index, index + 4), expected);
            }
          }
        });
      }
    },
  );
}
