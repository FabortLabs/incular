import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'debug bypass affects retained clips but not clips inside a picture',
    () async {
      const ui.Rect crop = ui.Rect.fromLTWH(6, 6, 30, 48);
      const ui.Rect capture = ui.Rect.fromLTWH(0, 0, 100, 60);
      final factories = <ContainerLayer Function()>[
        () => ClipRectLayer(clipRect: crop),
        () => ClipRRectLayer(
          clipRRect: ui.RRect.fromRectAndRadius(
            crop,
            const ui.Radius.circular(6),
          ),
        ),
        () => ClipRSuperellipseLayer(
          clipRSuperellipse: ui.RSuperellipse.fromRectAndRadius(
            crop,
            const ui.Radius.circular(6),
          ),
        ),
        () => ClipPathLayer(clipPath: ui.Path()..addOval(crop)),
      ];
      final previous = debugDisableClipLayers;
      try {
        for (final makeClip in factories) {
          for (final bypass in <bool>[false, true, false]) {
            debugDisableClipLayers = bypass;
            final root = OffsetLayer();
            final lease = LayerHandle<OffsetLayer>(root);
            final opacity = OpacityLayer(alpha: 128);
            final clip = makeClip();
            root.append(opacity);
            opacity.append(clip);
            final recorder = ui.PictureRecorder();
            final canvas = ui.Canvas(recorder);
            canvas.clipRect(const ui.Rect.fromLTWH(0, 0, 80, 60));
            canvas.drawRect(
              capture,
              ui.Paint()..color = const ui.Color(0xFFFF0000),
            );
            clip.append(
              PictureLayer(capture)..picture = recorder.endRecording(),
            );
            try {
              final image = await root.toImage(capture, pixelRatio: 1);
              try {
                final data = (await image.toByteData())!.buffer.asUint8List();
                int alphaAt(int x, int y) => data[(y * 100 + x) * 4 + 3];
                expect(alphaAt(20, 20), 128);
                expect(alphaAt(60, 20), bypass ? 128 : 0);
                expect(alphaAt(90, 20), 0);
              } finally {
                image.dispose();
              }
            } finally {
              lease.layer = null;
            }
          }
        }
      } finally {
        debugDisableClipLayers = previous;
      }
    },
  );
}
