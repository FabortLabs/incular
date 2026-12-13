import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testPlacement(bounded: false);
  testPlacement(bounded: true);
}

void testPlacement({required bool bounded}) {
  testWidgets(
    bounded
        ? 'A bounded foreground Gaussian follows scale and quarter-turn placement'
        : 'A foreground Gaussian follows scale and quarter-turn placement',
    (tester) async {
      const key = ValueKey('capture');
      Future<List<int>> capture({
        required double sourceWidth,
        required double sigmaX,
        required double sigmaY,
        Matrix4? transform,
        bool column = false,
        bool wrapped = false,
        double? sampleWidth,
      }) async {
        final filtered = ImageFiltered(
          imageFilter: ui.ImageFilter.blur(
            sigmaX: sigmaX,
            sigmaY: sigmaY,
            tileMode: bounded ? ui.TileMode.decal : null,
            bounds: bounded
                ? Rect.fromLTWH(0, 0, sampleWidth ?? sourceWidth, 4)
                : null,
          ),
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
      if (bounded) {
        // Impeller interpolates the outer halo when the layer is scaled.
        // Compare an interior halo sample shared by both wide kernels.
        expect(wide[43], greaterThan(narrow[43]));
        expect(scaled[43], wide[43]);
      } else {
        expect(scaled, wide);
      }
      expect(narrow, isNot(wide));
      final wrapped = await capture(
        sourceWidth: 4,
        sigmaX: 4,
        sigmaY: 0,
        transform: Matrix4.diagonal3Values(2, 1, 1),
        wrapped: true,
      );
      expect(wrapped, scaled);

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
      expect(vertical[39], greaterThan(0));

      if (bounded && Platform.environment['FLUTTER_TEST_IMPELLER'] == 'true') {
        for (final (width, sigma, first, last) in <(double, double, int, int)>[
          (4, 1, 29, 34),
          (4, 3, 25, 38),
          (4, 5, 22, 41),
          (4, 5.75, 21, 42),
          (8, 1, 27, 33),
          (8, 3, 23, 36),
          (8, 5, 20, 40),
          (8, 5.75, 19, 41),
        ]) {
          for (final (dx, offset) in <(double, int)>[
            (0, 0),
            (0.25, 0),
            (0.5, 1),
            (0.75, 1),
            (1, 1),
          ]) {
            final profile = await capture(
              sourceWidth: width,
              sigmaX: sigma,
              sigmaY: 0,
              sampleWidth: 4,
              transform: dx == 0 ? null : Matrix4.translationValues(dx, 0, 0),
            );
            expect(
              profile,
              List.generate(
                64,
                (x) => x >= first + offset && x <= last + offset ? 255 : 0,
              ),
              reason:
                  'Source width $width, sampling width 4, sigma $sigma, dx $dx',
            );
          }
        }

        for (final (width, sigma, first, lastOpaque, edge)
            in <(double, double, int, int, List<int>)>[
              (4, 6, 20, 43, []),
              (8, 6, 18, 42, [191, 64]),
              (8, 8, 15, 43, [191, 64]),
              (8, 12, 8, 49, [223, 159, 96, 32]),
            ]) {
          for (final (dx, offset) in <(double, int)>[(0, 0), (0.5, 1)]) {
            final profile = await capture(
              sourceWidth: width,
              sigmaX: sigma,
              sigmaY: 0,
              sampleWidth: 4,
              transform: dx == 0 ? null : Matrix4.translationValues(dx, 0, 0),
            );
            expect(
              profile,
              [
                ...List.filled(first + offset, 0),
                ...List.filled(lastOpaque - first + 1, 255),
                ...edge,
                ...List.filled(63 - lastOpaque - edge.length - offset, 0),
              ],
              reason:
                  'Downsampled halo, source width $width, sigma $sigma, dx $dx',
            );
          }
        }

        for (final (sigma, radius) in <(double, int)>[
          (0.5, 0),
          (1, 1),
          (1.5, 2),
          (2, 3),
          (3, 5),
          (4, 6),
        ]) {
          final profile = await capture(
            sourceWidth: 4,
            sigmaX: sigma,
            sigmaY: 0,
          );
          expect(
            profile,
            List.generate(
              64,
              (x) => x >= 30 - radius && x <= 33 + radius ? 255 : 0,
            ),
            reason: 'Bounded sigma $sigma',
          );
        }
      }
    },
  );
}
