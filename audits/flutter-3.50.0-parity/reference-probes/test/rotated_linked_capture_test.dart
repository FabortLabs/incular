// Authored companion to widget_inspector_test.dart:6000.
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

PictureLayer ink(double width, double height, int argb) {
  final bounds = ui.Rect.fromLTWH(0, 0, width, height);
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder).drawRect(bounds, ui.Paint()..color = ui.Color(argb));
  return PictureLayer(bounds)..picture = recorder.endRecording();
}

Matrix4 quarterTurn(double direction, double x, double y) => Matrix4.identity()
  ..setEntry(0, 0, 0)
  ..setEntry(1, 1, 0)
  ..setEntry(0, 1, -direction)
  ..setEntry(1, 0, direction)
  ..setEntry(0, 3, x)
  ..setEntry(1, 3, y);

void main() {
  testWidgets('cropped follower retains its relative rotation without capturing its leader', (
    WidgetTester tester,
  ) async {
    const red = 0xffff0000;
    const green = 0xff00ff00;
    const blue = 0xff0000ff;
    final root = OffsetLayer();
    final handle = LayerHandle<OffsetLayer>(root);
    final link = LayerLink();
    final leader = LeaderLayer(link: link)..append(ink(16, 16, red));
    final leaderBranch = TransformLayer(transform: quarterTurn(1, 30, 50))..append(leader);
    final follower = FollowerLayer(link: link, showWhenUnlinked: false)..append(ink(8, 6, green));
    final capture = OffsetLayer()
      ..append(ink(12, 12, blue))
      ..append(follower);
    final followerBranch = TransformLayer(transform: quarterTurn(-1, 90, 20))..append(capture);
    root
      ..append(leaderBranch)
      ..append(followerBranch)
      ..attach(Object());
    addTearDown(() {
      root.detach();
      handle.layer = null;
    });

    await tester.runAsync(() async {
      Future<ByteData> read(OffsetLayer layer, ui.Rect bounds, int width, int height) async {
        final image = await layer.toImage(bounds);
        try {
          expect((image.width, image.height), (width, height));
          return (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
        } finally {
          image.dispose();
        }
      }

      const window = ui.Rect.fromLTWH(0, 0, 120, 75);
      final before = await read(root, window, 120, 75);
      expect(before.getUint32(4 * (50 * 120 + 24)), 0x00ff00ff);
      expect(before.getUint32(4 * (50 * 120 + 23)), 0xff0000ff);
      expect(before.getUint32(4 * (8 * 120 + 90)), 0x0000ffff);

      final crop = await read(capture, const ui.Rect.fromLTWH(-40, -68, 54, 82), 54, 82);
      for (var y = 0; y < 82; y++) {
        for (var x = 0; x < 54; x++) {
          final color = switch ((x, y)) {
            (>= 2 && < 10, >= 2 && < 8) => 0x00ff00ff,
            (>= 40 && < 52, >= 68 && < 80) => 0x0000ffff,
            _ => 0,
          };
          expect(crop.getUint32(4 * (y * 54 + x)), color, reason: 'pixel ($x, $y)');
        }
      }
      final after = await read(root, window, 120, 75);
      expect(after.buffer.asUint8List(), before.buffer.asUint8List());
    });
  });
}
