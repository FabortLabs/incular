import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'RawImage rereads animated opacity without replacing its source',
    (WidgetTester tester) async {
      final image = (await tester.runAsync(() async {
        final recorder = ui.PictureRecorder();
        ui.Canvas(recorder)
            .drawColor(const ui.Color(0xFFFFFFFF), ui.BlendMode.src);
        final picture = recorder.endRecording();
        try {
          return await picture.toImage(1, 1);
        } finally {
          picture.dispose();
        }
      }))!;
      final opacity = AnimationController(vsync: tester, value: 0.25);
      addTearDown(image.dispose);
      addTearDown(opacity.dispose);
      const boundary = ValueKey<String>('raw image boundary');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: RepaintBoundary(
              key: boundary,
              child: RawImage(
                image: image,
                width: 30,
                height: 20,
                fit: BoxFit.fill,
                debugImageLabel: 'Live raw preview',
                opacity: opacity,
              ),
            ),
          ),
        ),
      );
      final finder = find.byType(RawImage);
      final original = tester.renderObject<RenderImage>(finder);
      final layer = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundary),
      );

      Future<int> paintAlpha() async {
        final frame = (await tester.runAsync(() => layer.toImage()))!;
        try {
          final data = (await tester.runAsync(
            () => frame.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
          ))!;
          return data.getUint8((10 * frame.width + 15) * 4 + 3);
        } finally {
          frame.dispose();
        }
      }

      expect(original.debugImageLabel, 'Live raw preview');
      expect(original.opacity, same(opacity));
      expect(tester.getSize(finder), const Size(30, 20));
      expect(await paintAlpha(), closeTo(64, 1));

      opacity.value = 0.75;
      await tester.pump();
      expect(tester.renderObject(finder), same(original));
      expect(original.image!.isCloneOf(image), isTrue);
      expect(tester.getSize(finder), const Size(30, 20));
      expect(await paintAlpha(), closeTo(191, 1));
    },
  );
}
