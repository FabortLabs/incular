import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Capture the complete default logo golden surface', (tester) async {
    final key = GlobalKey();
    // The unchanged upstream golden uses an undecorated, filling test view
    // with a Container whose only decoration is the default Flutter logo.
    await tester.pumpWidget(RepaintBoundary(
      key: key,
      child: Container(decoration: const FlutterLogoDecoration()),
    ));
    final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(key));
    expect(boundary.size, const Size(800, 600));
    final bytes = await tester.runAsync(() async {
      final image = await boundary.toImage(pixelRatio: 1);
      try {
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        return data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
      } finally {
        image.dispose();
      }
    });
    expect(bytes!.length, 800 * 600 * 4);
    File('flutter-logo-800x600.rgba').writeAsBytesSync(bytes);
  });
}
