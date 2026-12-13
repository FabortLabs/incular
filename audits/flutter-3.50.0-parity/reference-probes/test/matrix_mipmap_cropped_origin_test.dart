import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('Half-scale mip footprint with content away from the capture origin', () async {
    const blue = ui.Rect.fromLTWH(0, 0, 32, 8);
    final matrix = Float64List.fromList([.5, 0, 0, 0, 0, .5, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
    var index = 0;
    for (final extension in <ui.Rect?>[
      null,
      const ui.Rect.fromLTWH(31, -3, 2, 1),
      const ui.Rect.fromLTWH(31, 9, 2, 1),
      const ui.Rect.fromLTWH(-3, 0, 1, 1),
    ]) {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      canvas.saveLayer(
        extension == null ? blue : blue.expandToInclude(extension),
        ui.Paint()..imageFilter = ui.ImageFilter.matrix(matrix),
      );
      canvas.drawRect(
        blue,
        ui.Paint()
          ..isAntiAlias = false
          ..color = const ui.Color(0xff0000ff),
      );
      if (extension != null) {
        canvas.drawRect(
          extension,
          ui.Paint()
            ..isAntiAlias = false
            ..color = const ui.Color(0xffff0000),
        );
      }
      canvas.restore();
      final picture = recorder.endRecording();
      final image = await picture.toImage(24, 12);
      final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
      List<int> alphaAtColumn(int x) => <int>[
        for (var y = 0; y <= 6; y++) bytes.getUint8(4 * (24 * y + x) + 3),
      ];
      const expected = <List<List<int>>>[
        [
          [255, 255, 255, 255, 0, 0, 0],
          [255, 255, 255, 255, 0, 0, 0],
          [0, 0, 0, 0, 0, 0, 0],
        ],
        [
          [235, 255, 255, 255, 0, 0, 0],
          [221, 238, 238, 238, 0, 0, 0],
          [41, 48, 48, 48, 0, 0, 0],
        ],
        [
          [255, 255, 255, 255, 0, 0, 0],
          [238, 238, 238, 238, 57, 0, 0],
          [48, 48, 48, 48, 56, 0, 0],
        ],
        [
          [255, 255, 255, 255, 0, 0, 0],
          [255, 255, 255, 255, 0, 0, 0],
          [0, 0, 0, 0, 0, 0, 0],
        ],
      ];
      expect(<List<int>>[
        alphaAtColumn(2),
        alphaAtColumn(15),
        alphaAtColumn(16),
      ], expected[index++]);
      image.dispose();
      picture.dispose();
    }
  });
}
