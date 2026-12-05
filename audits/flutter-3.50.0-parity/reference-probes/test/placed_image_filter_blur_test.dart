import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A foreground Gaussian follows scale and quarter-turn placement',
    (tester) async {
      const key = ValueKey('capture');
      Future<List<int>> capture({
        required double sourceWidth,
        required double sigmaX,
        required double sigmaY,
        Matrix4? transform,
        bool column = false,
        bool wrapped = false,
      }) async {
        final filtered = ImageFiltered(
          imageFilter: ui.ImageFilter.blur(sigmaX: sigmaX, sigmaY: sigmaY),
          child: SizedBox(
            width: sourceWidth,
            height: 4,
            child: const ColoredBox(color: Color(0xffff0000)),
          ),
        );
        final placed = transform == null
            ? filtered
            : Transform(
                transform: transform,
                alignment: Alignment.center,
                child: filtered,
              );
        final paint = wrapped
            ? ColorFiltered(
                colorFilter: const ui.ColorFilter.mode(
                  Color(0xff0000ff),
                  BlendMode.srcIn,
                ),
                child: placed,
              )
            : placed;
        await tester.pumpWidget(
          Align(
            alignment: Alignment.topLeft,
            child: RepaintBoundary(
              key: key,
              child: SizedBox.square(
                dimension: 64,
                child: Center(child: paint),
              ),
            ),
          ),
        );
        final render = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(key),
        );
        return (await tester.runAsync(() async {
          final image = await render.toImage();
          final bytes = (await image.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          ))!;
          final profile = List<int>.generate(64, (i) {
            final (x, y) = column ? (31, i) : (i, 31);
            return bytes.getUint8((y * image.width + x) * 4 + 3);
          });
          image.dispose();
          return profile;
        }))!;
      }

      final narrow = await capture(sourceWidth: 8, sigmaX: 4, sigmaY: 0);
      final wide = await capture(sourceWidth: 8, sigmaX: 8, sigmaY: 0);
      final scaled = await capture(
        sourceWidth: 4,
        sigmaX: 4,
        sigmaY: 0,
        transform: Matrix4.diagonal3Values(2, 1, 1),
      );
      expect(scaled, wide);
      expect(narrow, isNot(wide));
      expect(
        await capture(
          sourceWidth: 4,
          sigmaX: 4,
          sigmaY: 0,
          transform: Matrix4.diagonal3Values(2, 1, 1),
          wrapped: true,
        ),
        wide,
      );

      final vertical = await capture(
        sourceWidth: 4,
        sigmaX: 0,
        sigmaY: 4,
        column: true,
      );
      final quarter = Matrix4.identity()
        ..setEntry(0, 0, 0)
        ..setEntry(1, 1, 0)
        ..setEntry(0, 1, -1)
        ..setEntry(1, 0, 1);
      final rotated = await capture(
        sourceWidth: 4,
        sigmaX: 4,
        sigmaY: 0,
        column: true,
        transform: quarter,
      );
      expect(rotated, vertical);
      expect(vertical[40], greaterThan(0));
    },
  );
}
