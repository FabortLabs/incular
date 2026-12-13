// Isolate filter kernels from antialiasing differences in the original
// Placeholder source. Both implementations paint the same integer-aligned
// alpha pattern and capture it with and without each filter.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _target = Size(64, 48);
const _inputs = <(double, double, double, double, int)>[
  (7, 7, 6, 4, 255),
  (13, 7, 3, 4, 129),
  (10, 11, 4, 3, 65),
  (20, 9, 2, 4, 193),
  (6, 17, 11, 2, 255),
];

Widget _source() => Stack(
  children: [
    for (final (x, y, w, h, a) in _inputs)
      Positioned(
        left: x,
        top: y,
        width: w,
        height: h,
        child: ColoredBox(color: Color.fromARGB(a, 255, 255, 255)),
      ),
  ],
);

void main() {
  testWidgets('Isolate blur and morphology with the same input alpha', (
    WidgetTester tester,
  ) async {
    final output = Platform.environment['INCULAR_FILTER_ISOLATION_DIR'];
    expect(output, isNotNull);
    final key = GlobalKey();
    for (final (name, filter, offset) in <(String, ui.ImageFilter?, Offset)>[
      ('source', null, Offset.zero),
      ('blur_1', ui.ImageFilter.blur(sigmaX: 1, sigmaY: 1), Offset.zero),
      ('blur_3', ui.ImageFilter.blur(sigmaX: 3, sigmaY: 3), Offset.zero),
      ('blur_10', ui.ImageFilter.blur(sigmaX: 10, sigmaY: 10), Offset.zero),
      (
        'blur_offset',
        ui.ImageFilter.blur(sigmaX: 3, sigmaY: 3),
        const Offset(5, 6),
      ),
      ('dilate', ui.ImageFilter.dilate(radiusX: 3, radiusY: 2), Offset.zero),
      ('erode', ui.ImageFilter.erode(radiusX: 1, radiusY: 1), Offset.zero),
    ]) {
      final source = _source();
      final filtered = filter == null
          ? source
          : ImageFiltered(imageFilter: filter, child: source);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox.fromSize(
              size: _target,
              child: RepaintBoundary(
                key: key,
                child: Transform.translate(offset: offset, child: filtered),
              ),
            ),
          ),
        ),
      );
      await tester.runAsync(() async {
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final raster = await boundary.toImage();
        try {
          final bytes = await raster.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          );
          expect(bytes!.lengthInBytes, _target.width * _target.height * 4);
          File('$output/flutter_$name.rgba').writeAsBytesSync(
            bytes.buffer.asUint8List(bytes.offsetInBytes, bytes.lengthInBytes),
          );
        } finally {
          raster.dispose();
        }
      });
    }
  });
}
