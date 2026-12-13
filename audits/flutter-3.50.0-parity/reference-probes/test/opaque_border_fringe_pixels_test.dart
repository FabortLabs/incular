import 'dart:ui' as ui;
import 'dart:typed_data';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const background = Color(0xffffab40);
const black = Color(0xff000000);
const boundary = ValueKey('paint capture');

Future<Uint8List> renderBorder(
  WidgetTester tester,
  bool circle,
  Color border,
) async {
  final side = BorderSide(width: 12, color: border);
  final Decoration decoration = circle
      ? ShapeDecoration(
          color: black,
          shape: CircleBorder(side: side),
        )
      : BoxDecoration(
          color: black,
          border: Border.fromBorderSide(side),
          borderRadius: const BorderRadius.all(Radius.circular(18)),
        );
  await tester.pumpWidget(
    Center(
      child: RepaintBoundary(
        key: boundary,
        child: ColoredBox(
          color: background,
          child: SizedBox.square(
            dimension: 80,
            child: Center(
              child: DecoratedBox(
                decoration: decoration,
                child: const SizedBox.square(dimension: 48),
              ),
            ),
          ),
        ),
      ),
    ),
  );
  final render = tester.renderObject<RenderRepaintBoundary>(
    find.byKey(boundary),
  );
  return (await tester.runAsync(() async {
    final image = await render.toImage();
    try {
      expect((image.width, image.height), (80, 80));
      final bytes = (await image.toByteData(
        format: ui.ImageByteFormat.rawRgba,
      ))!;
      return Uint8List.fromList(bytes.buffer.asUint8List());
    } finally {
      image.dispose();
    }
  }))!;
}

List<int> pixel(Uint8List data, int x, int y) {
  final start = (y * 80 + x) * 4;
  return data.sublist(start, start + 4);
}

void main() {
  for (final circle in [false, true]) {
    testWidgets('opaque border does not double-blend at the edge ($circle)', (
      tester,
    ) async {
      final opaque = await renderBorder(
        tester,
        circle,
        const Color(0xffffffff),
      );
      final nearly = await renderBorder(
        tester,
        circle,
        const Color(0xfeffffff),
      );
      expect(pixel(opaque, 16, 16), [255, 171, 64, 255]);
      expect(pixel(opaque, 40, 17), [255, 255, 255, 255]);
      expect(pixel(nearly, 40, 17), [254, 254, 254, 255]);
      expect(pixel(opaque, 40, 40), [0, 0, 0, 255]);
      expect(pixel(nearly, 40, 40), [0, 0, 0, 255]);
      final (x, y) = circle ? (22, 23) : (21, 21);
      final outerWhite = pixel(opaque, x, y);
      final interiorBleed = pixel(nearly, x, y);
      expect(outerWhite[1], greaterThan(interiorBleed[1] + 10));
      expect(outerWhite[2], greaterThan(interiorBleed[2] + 5));
      // The opacity switch changes a corner pixel by more than the one
      // available opacity level, but never paints the corner outside the path.
      print(
        'circle=$circle corner=($x,$y) opaque=$outerWhite near=$interiorBleed',
      );
    });
  }
}
