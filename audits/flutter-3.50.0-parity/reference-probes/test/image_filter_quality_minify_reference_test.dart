import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const encoded =
    'iVBORw0KGgoAAAANSUhEUgAAAAMAAAADCAIAAADZSiLoAAAAG0lEQVQI12NkYGD4//8/A5z6//8/w////yEcAMtwDvNdEcL4AAAAAElFTkSuQmCC';

void main() {
  testWidgets('omitted filter quality really uses medium for minification', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1, 1));
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final source = MemoryImage(base64Decode(encoded));
    await precacheTestImage(source);

    Future<List<int>> sample(ui.FilterQuality? quality) async {
      await tester.pumpWidget(
        quality == null
            ? Image(image: source)
            : Image(image: source, filterQuality: quality),
      );
      final finder = find.byType(Image);
      expect(
        tester.widget<Image>(finder).filterQuality,
        quality ?? ui.FilterQuality.medium,
      );
      return (await tester.runAsync(() async {
        final image = await captureImage(finder.evaluate().single);
        try {
          expect((image.width, image.height), (1, 1));
          final bytes = (await image.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          ))!;
          return List<int>.generate(4, bytes.getUint8);
        } finally {
          image.dispose();
        }
      }))!;
    }

    final defaultColor = await sample(null);
    final medium = await sample(ui.FilterQuality.medium);
    final low = await sample(ui.FilterQuality.low);
    expect(defaultColor, medium);
    expect(medium, [159, 159, 159, 255]);
    expect(low, [0, 0, 0, 255]);
  });
}
