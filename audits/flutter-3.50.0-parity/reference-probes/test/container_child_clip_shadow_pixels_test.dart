import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart' show debugDisableShadows;
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Future<ByteData> capture(WidgetTester tester, Size size, Widget child) async {
  const key = ValueKey<String>('captured container');
  await tester.pumpWidget(
    Directionality(
      textDirection: TextDirection.ltr,
      child: Align(
        alignment: Alignment.topLeft,
        child: RepaintBoundary(
          key: key,
          child: SizedBox(width: size.width, height: size.height, child: child),
        ),
      ),
    ),
  );
  final RenderRepaintBoundary boundary = tester.renderObject(find.byKey(key));
  return (await tester.runAsync(() async {
    final ui.Image image = await boundary.toImage();
    try {
      expect((image.width, image.height), (size.width, size.height));
      return (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
    } finally {
      image.dispose();
    }
  }))!;
}

int pixel(ByteData bytes, int width, int x, int y) =>
    bytes.getUint32((y * width + x) * 4);

void main() {
  const int white = 0xffffffff;
  const int green = 0x00ff00ff;
  testWidgets(
    'hard clipping changes only the child circle mask, not the fill',
    (tester) async {
      const Size size = Size(100, 60);
      for (final Clip clip in <Clip>[Clip.none, Clip.hardEdge]) {
        final ByteData output = await capture(
          tester,
          size,
          ColoredBox(
            color: const Color(0xffffffff),
            child: Container(
              clipBehavior: clip,
              decoration: const BoxDecoration(shape: BoxShape.circle),
              child: const ColoredBox(color: Color(0xff00ff00)),
            ),
          ),
        );
        final List<int> leftEdges = <int>[];
        for (int y = 0; y < 60; ++y) {
          final List<int> row = List<int>.generate(
            100,
            (int x) => pixel(output, 100, x, y),
          );
          final int left = row.indexOf(green);
          final int right = row.lastIndexOf(green);
          expect(left, isNonNegative);
          expect(right, 99 - left);
          expect(row, <int>[
            ...List<int>.filled(left, white),
            ...List<int>.filled(right - left + 1, green),
            ...List<int>.filled(left, white),
          ]);
          leftEdges.add(left);
        }
        if (clip == Clip.none) {
          expect(leftEdges, List<int>.filled(60, 0));
        } else {
          final List<int> topHalf = <int>[
            45,
            41,
            38,
            36,
            34,
            33,
            32,
            30,
            29,
            28,
            27,
            27,
            26,
            25,
            24,
            24,
            23,
            23,
            22,
            22,
            22,
            21,
            21,
            21,
            21,
            20,
            20,
            20,
            20,
            20,
          ];
          expect(leftEdges, <int>[...topHalf, ...topHalf.reversed]);
        }
      }
    },
  );

  testWidgets('hard clipping the empty child cannot cut the exterior shadow', (
    tester,
  ) async {
    final bool original = debugDisableShadows;
    try {
      for (final bool blurred in <bool>[false, true]) {
        debugDisableShadows = !blurred;
        final List<ByteData> frames = <ByteData>[];
        for (final Clip clip in <Clip>[Clip.none, Clip.hardEdge]) {
          frames.add(
            await capture(
              tester,
              const Size(110, 110),
              Padding(
                padding: const EdgeInsets.all(30),
                child: Container(
                  clipBehavior: clip,
                  decoration: const BoxDecoration(
                    color: Color(0xfff44336),
                    borderRadius: BorderRadius.all(Radius.circular(30)),
                    boxShadow: <BoxShadow>[
                      BoxShadow(
                        color: Color(0xff2196f3),
                        spreadRadius: 10,
                        blurRadius: 20,
                      ),
                    ],
                  ),
                  child: const SizedBox(width: 50, height: 50),
                ),
              ),
            ),
          );
        }
        expect(frames[1].buffer.asUint8List(), frames[0].buffer.asUint8List());
        expect(pixel(frames[1], 110, 55, 55), 0xf44336ff);
        final int outside = pixel(frames[1], 110, 55, 20);
        if (blurred) {
          expect(outside & 0xff, inInclusiveRange(1, 254));
          expect(outside >> 8 & 0xff, greaterThan(outside >> 24));
        } else {
          expect(outside, 0x2196f3ff);
        }
      }
    } finally {
      debugDisableShadows = original;
    }
  });
}
