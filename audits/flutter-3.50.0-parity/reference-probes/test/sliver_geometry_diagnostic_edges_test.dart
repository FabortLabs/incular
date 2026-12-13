import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('SliverGeometry diagnostics keep invalid values and explicit visibility', () {
    final List<SliverGeometry> geometries = <SliverGeometry>[
      const SliverGeometry(paintExtent: -2.0),
      const SliverGeometry(visible: true),
      const SliverGeometry(
        scrollExtent: 13.25,
        paintExtent: 5.0,
        paintOrigin: -1.0,
        maxPaintExtent: double.infinity,
        layoutExtent: 3.0,
        hitTestExtent: 2.0,
        visible: false,
        hasVisualOverflow: true,
        scrollOffsetCorrection: -4.0,
        cacheExtent: 4.5,
      ),
    ];
    expect(geometries.map((SliverGeometry value) => value.toString()), <String>[
      'SliverGeometry(scrollExtent: 0.0, paintExtent: -2.0 (!), maxPaintExtent: 0.0, '
          'cacheExtent: -2.0)',
      'SliverGeometry(scrollExtent: 0.0, paintExtent: 0.0, maxPaintExtent: 0.0)',
      'SliverGeometry(scrollExtent: 13.3, paintExtent: 5.0 but not painting, paintOrigin: -1.0, '
          'layoutExtent: 3.0, maxPaintExtent: Infinity, hitTestExtent: 2.0, hasVisualOverflow: true, '
          'scrollOffsetCorrection: -4.0, cacheExtent: 4.5)',
    ]);
  });
}
