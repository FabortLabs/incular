// Run via replay-original-matrix-filter-linux.sh, which supplies the PNG.
import 'dart:io';
import 'dart:math';
import 'dart:ui';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Shared bitmap inputs for the matrix image fixtures', (
    WidgetTester tester,
  ) async {
    final image = (await tester.runAsync(() async {
      final bytes = await File('test/image_filter_matrix_source.png')
          .readAsBytes();
      final codec = await instantiateImageCodec(bytes);
      try {
        return (await codec.getNextFrame()).image;
      } finally {
        codec.dispose();
      }
    }))!;
    addTearDown(image.dispose);
    for (final (suffix, filter, offset) in <(String, ImageFilter?, Offset)>[
      ('_bitmap', null, Offset.zero),
      (
        '_bitmap_scale',
        ImageFilter.matrix(Matrix4.diagonal3Values(0.5, 0.5, 1.0).storage),
        Offset.zero,
      ),
      (
        '_bitmap_offset',
        ImageFilter.matrix(Matrix4.rotationZ(pi / 18).storage),
        const Offset(50, 50),
      ),
    ]) {
      Widget child = RawImage(
        image: image,
        alignment: Alignment.topLeft,
        filterQuality: FilterQuality.none,
      );
      if (filter != null) {
        child = ImageFiltered(imageFilter: filter, child: child);
      }
      final key = GlobalKey();
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: Transform.translate(offset: offset, child: child),
        ),
      );
      await expectLater(
        find.byKey(key),
        matchesGoldenFile('image_filter_matrix$suffix.png'),
      );
    }
  });
}
