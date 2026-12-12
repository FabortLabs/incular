import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _error =
    'Unable to load asset: "missing-asset".\n'
    'The asset does not exist or has empty data.';

class _DelayedBundle extends CachingAssetBundle {
  final pending = Completer<ByteData>();

  @override
  Future<ByteData> load(String key) async {
    if (key == 'AssetManifest.bin') {
      return const StandardMessageCodec().encodeMessage(<String, Object>{})!;
    }
    expect(key, 'missing-asset');
    return pending.future;
  }
}

void main() {
  testWidgets('A missing image reports before painting its debug placeholder', (
    WidgetTester tester,
  ) async {
    final bundle = _DelayedBundle();
    final key = GlobalKey();
    await tester.pumpWidget(
      DefaultAssetBundle(
        bundle: bundle,
        child: Center(
          child: RepaintBoundary(
            key: key,
            child: Container(
              width: 150,
              height: 50,
              decoration: BoxDecoration(
                border: Border.all(width: 2, color: const Color(0xff00ff99)),
              ),
              child: Image.asset('missing-asset'),
            ),
          ),
        ),
      ),
    );
    Future<ByteData> pixels() async {
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final im = (await tester.runAsync(() => boundary.toImage()))!;
      expect((im.width, im.height), (150, 50));
      final bytes = (await tester.runAsync(
        () => im.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
      ))!;
      im.dispose();
      return bytes;
    }

    int pixel(ByteData data, int x, int y) => data.getUint32(4 * (y * 150 + x));
    final before = await pixels();
    expect(pixel(before, 1, 25), 0x00ff99ff);
    expect(pixel(before, 75, 25), 0);
    expect(tester.takeException(), isNull);
    bundle.pending.completeError(FlutterError(_error));
    await tester.idle();
    expect(tester.takeException().toString(), _error);
    await tester.pump();

    final after = await pixels();
    expect(pixel(after, 0, 25), 0x00ff99ff);
    var hasPlaceholder = false;
    for (var i = 0; i < after.lengthInBytes; i += 4) {
      if (after.getUint8(i) > 120 &&
          after.getUint8(i + 1) < 10 &&
          after.getUint8(i + 2) > 20 &&
          after.getUint8(i + 3) > 100) {
        hasPlaceholder = true;
        break;
      }
    }
    expect(hasPlaceholder, isTrue);
    await tester.pump();
    expect(tester.takeException(), isNull);
  });
}
