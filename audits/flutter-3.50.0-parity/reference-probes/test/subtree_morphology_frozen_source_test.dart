import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> rgba(ui.Image image) async {
  final raw = (await image.toByteData(
    format: ui.ImageByteFormat.rawStraightRgba,
  ))!;
  return raw.buffer.asUint8List(raw.offsetInBytes, raw.lengthInBytes);
}

void main() {
  testWidgets('Live and frozen Placeholder morphology', (tester) async {
    final key = GlobalKey();
    final output = Platform.environment['INCULAR_FROZEN_MORPHOLOGY_DIR'];
    if (output != null) Directory(output).createSync(recursive: true);

    final originalSize = tester.view.physicalSize;
    addTearDown(tester.view.resetPhysicalSize);

    Future<ui.Image> capture(Widget child, {int margin = 0}) async {
      if (margin != 0) {
        final scale = tester.view.devicePixelRatio;
        tester.view.physicalSize = ui.Size(
          (800 + 2 * margin) * scale,
          (600 + 2 * margin) * scale,
        );
        child = Padding(
          padding: EdgeInsets.all(margin.toDouble()),
          child: child,
        );
      } else {
        tester.view.physicalSize = originalSize;
      }
      await tester.pumpWidget(RepaintBoundary(key: key, child: child));
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final image = (await tester.runAsync(boundary.toImage))!;
      expect((image.width, image.height), (800 + 2 * margin, 600 + 2 * margin));
      return image;
    }

    for (final (name, stroke, filter) in [
      ('dilate', 2.0, ui.ImageFilter.dilate(radiusX: 10, radiusY: 10)),
      ('erode', 4.0, ui.ImageFilter.erode(radiusX: 1, radiusY: 1)),
    ]) {
      final placeholder = Placeholder(strokeWidth: stroke);
      final source = await capture(placeholder);
      final native = await capture(
        ImageFiltered(imageFilter: filter, child: placeholder),
      );
      final frozen = await capture(
        ImageFiltered(
          imageFilter: filter,
          child: RawImage(image: source, filterQuality: ui.FilterQuality.none),
        ),
      );
      try {
        final result = (await tester.runAsync(
          () async => [
            await rgba(source),
            await rgba(native),
            await rgba(frozen),
          ],
        ))!;
        final live = result[1];
        final flat = result[2];
        final first = name == 'dilate' ? (39, 11, 242, 246) : (5, 1, 159, 158);
        final (x, y, liveAlpha, flatAlpha) = first;
        final index = (800 * y + x) * 4 + 3;
        expect(
          [live[index], flat[index]],
          [liveAlpha, flatAlpha],
          reason: name,
        );
        for (final margin in [1, 2]) {
          final padded = await capture(placeholder, margin: margin);
          try {
            final data = (await tester.runAsync(() => rgba(padded)))!;
            expect(
              data[4 * ((margin - 1) * (800 + 2 * margin) + 400 + margin) + 3],
              greaterThan(0),
              reason: 'the padded source preserves ink outside the viewport',
            );
            if (output != null) {
              File('$output/${name}_padded_$margin.rgba')
                  .writeAsBytesSync(data);
            }
          } finally {
            padded.dispose();
          }
        }
        if (output != null) {
          for (final (label, data) in [
            ('source', result[0]),
            ('live', live),
            ('frozen', flat),
          ]) {
            File('$output/${name}_$label.rgba').writeAsBytesSync(data);
          }
        }
      } finally {
        await tester.pumpWidget(const SizedBox());
        frozen.dispose();
        native.dispose();
        source.dispose();
      }
    }
  });
}
