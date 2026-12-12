import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Subtree blur resolves tile modes at the filtered source edges', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
    const samples = <ui.TileMode, List<int>>{
      ui.TileMode.clamp: [
        0x00000000,
        0xff0000ff,
        0xff0000ff,
        0xff0000ff,
        0xff0000ff,
        0xfe0001ff,
        0xf0000fff,
        0xb2004dff,
        0x4d00b2ff,
        0x0f00f0ff,
        0x0100feff,
        0x0000ffff,
        0x0000ffff,
        0x0000ffff,
        0x0000ffff,
        0x00000000,
        0x00000000,
      ],
      ui.TileMode.repeated: [
        0x00000000,
        0x1000efff,
        0x1000efff,
        0x4d00b2ff,
        0xb2004dff,
        0xef0010ff,
        0xef0010ff,
        0xb2004dff,
        0x4d00b2ff,
        0x1000efff,
        0x1000efff,
        0x4d00b2ff,
        0xb2004dff,
        0xef0010ff,
        0xef0010ff,
        0x00000000,
        0x00000000,
      ],
      ui.TileMode.mirror: [
        0x00000000,
        0xf0000fff,
        0xfe0001ff,
        0xff0000ff,
        0xff0000ff,
        0xfe0001ff,
        0xf0000fff,
        0xb2004dff,
        0x4d00b2ff,
        0x0f00f0ff,
        0x0100feff,
        0x0000ffff,
        0x0000ffff,
        0x0100feff,
        0x0f00f0ff,
        0x00000000,
        0x00000000,
      ],
      ui.TileMode.decal: [
        0x00000000,
        0xff000001,
        0xff00000f,
        0xff00004d,
        0xff0000b2,
        0xfe0001f0,
        0xf0000ffe,
        0xb2004dff,
        0x4d00b2ff,
        0x0f00f0fe,
        0x0100fef0,
        0x0000ffb2,
        0x0000ff4d,
        0x0000ff0f,
        0x0000ff01,
        0x00000000,
        0x00000000,
      ],
    };
    for (final vertical in <bool>[false, true]) {
      for (final mode in ui.TileMode.values) {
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
                        left: 8,
                        top: 8,
                        width: vertical ? 6 : 8,
                        height: vertical ? 8 : 6,
                        child: ImageFiltered(
                          imageFilter: ui.ImageFilter.blur(
                            sigmaX: vertical ? 0 : 1,
                            sigmaY: vertical ? 1 : 0,
                            tileMode: mode,
                          ),
                          child: Flex(
                            direction: vertical ? Axis.vertical : Axis.horizontal,
                            children: const <Widget>[
                              Expanded(
                                child: SizedBox.expand(child: ColoredBox(color: Color(0xffff0000))),
                              ),
                              Expanded(
                                child: SizedBox.expand(child: ColoredBox(color: Color(0xff0000ff))),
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
          final image = await boundary.toImage(pixelRatio: 1);
          final pixels = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
          expect(
            [
              for (var i = 4; i < 21; i++)
                pixels.getUint32((vertical ? i * 24 + 11 : 11 * 24 + i) * 4),
            ],
            samples[mode],
            reason: '$mode vertical=$vertical',
          );
          image.dispose();
        });
      }
    }
  });
}
