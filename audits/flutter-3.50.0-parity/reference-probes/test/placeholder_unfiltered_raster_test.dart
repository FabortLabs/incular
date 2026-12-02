// Compare the unfiltered source used by the full-size image-filter
// fixtures, separately from blur and morphology.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Unfiltered Placeholder supplies the filter source pixels', (
    WidgetTester tester,
  ) async {
    final output = Platform.environment['INCULAR_PLACEHOLDER_RASTER_DIR'];
    expect(output, isNotNull);
    final key = GlobalKey();
    for (final (name, stroke, offset) in <(String, double, Offset)>[
      ('thin', 2, Offset.zero),
      ('thick', 4, Offset.zero),
      ('offset', 2, const Offset(50, 50)),
    ]) {
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: Transform.translate(
            offset: offset,
            child: Placeholder(strokeWidth: stroke),
          ),
        ),
      );
      await tester.runAsync(() async {
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final image = await boundary.toImage();
        try {
          expect(image.width, 800);
          expect(image.height, 600);
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          File('$output/flutter_$name.rgba').writeAsBytesSync(
            data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
          );
        } finally {
          image.dispose();
        }
      });
    }
  });
}
