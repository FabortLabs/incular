import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

ui.Image _solid(Color color) {
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder).drawRect(const ui.Rect.fromLTWH(0, 0, 4, 4), ui.Paint()..color = color);
  final picture = recorder.endRecording();
  final image = picture.toImageSync(4, 4);
  picture.dispose();
  return image;
}

Future<void> _expectAll(ui.Image image, int expected) async {
  final data = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
  for (var i = 0; i < data.lengthInBytes; i += 4) {
    expect(data.getUint32(i), expected);
  }
}

void main() {
  testWidgets('replacing RawImage releases its handle but not prior raster output', (tester) async {
    const key = ValueKey('image');
    const boundaryKey = ValueKey('captured');
    final red = _solid(const Color(0xffff0000));
    final blue = _solid(const Color(0xff0000ff));
    final redAlias = red.clone();
    addTearDown(red.dispose);
    addTearDown(redAlias.dispose);
    addTearDown(blue.dispose);

    Future<void> mount(ui.Image? image) => tester.pumpWidget(
      Center(
        child: RepaintBoundary(
          key: boundaryKey,
          child: RawImage(key: key, image: image, width: 16, height: 16, fit: BoxFit.fill),
        ),
      ),
    );
    Future<ui.Image> capture() async {
      final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(boundaryKey));
      final image = (await tester.runAsync(boundary.toImage))!;
      expect((image.width, image.height), (16, 16));
      return image;
    }
    RenderImage render() => tester.renderObject<RenderImage>(find.byKey(key));

    await mount(red);
    final original = render();
    final firstHandle = original.image;
    expect(red.debugGetOpenHandleStackTraces(), hasLength(3));
    final oldPixels = await capture();
    addTearDown(oldPixels.dispose);

    await mount(redAlias);
    expect(render(), same(original));
    expect(original.image, same(firstHandle));
    expect(red.debugGetOpenHandleStackTraces(), hasLength(3));

    await mount(blue);
    expect(render(), same(original));
    expect(red.debugGetOpenHandleStackTraces(), hasLength(2));
    expect(blue.debugGetOpenHandleStackTraces(), hasLength(2));
    final replacement = await capture();
    addTearDown(replacement.dispose);

    await mount(null);
    expect(render(), same(original));
    expect(original.image, isNull);
    expect(blue.debugGetOpenHandleStackTraces(), hasLength(1));
    final cleared = await capture();
    addTearDown(cleared.dispose);

    await tester.runAsync(() async {
      await _expectAll(oldPixels, 0xff0000ff);
      await _expectAll(replacement, 0x0000ffff);
      await _expectAll(cleared, 0x00000000);
    });

    await mount(red);
    expect(red.debugGetOpenHandleStackTraces(), hasLength(3));
    await tester.pumpWidget(const SizedBox());
    expect(original.image, isNull);
    expect(red.debugGetOpenHandleStackTraces(), hasLength(2));
  });

  testWidgets('RawImage defaults to medium filtering when minified', (tester) async {
    final recorder = ui.PictureRecorder();
    final canvas = ui.Canvas(recorder);
    final white = ui.Paint()..color = const Color(0xffffffff);
    final black = ui.Paint()..color = const Color(0xff000000);
    canvas.drawRect(const ui.Rect.fromLTWH(0, 0, 16, 16), black);
    canvas.drawRect(const ui.Rect.fromLTWH(0, 0, 3, 16), white);
    canvas.drawRect(const ui.Rect.fromLTWH(4, 0, 4, 16), white);
    final picture = recorder.endRecording();
    final source = picture.toImageSync(16, 16);
    picture.dispose();
    addTearDown(source.dispose);
    const boundary = ValueKey('filter result');
    const key = ValueKey('minified');

    Future<List<int>> render([FilterQuality? quality]) async {
      final child = quality == null
          ? RawImage(key: key, image: source, width: 2, height: 2)
          : RawImage(key: key, image: source, width: 2, height: 2, filterQuality: quality);
      await tester.pumpWidget(Center(child: RepaintBoundary(key: boundary, child: child)));
      final object = tester.renderObject<RenderImage>(find.byKey(key));
      expect(object.filterQuality, quality ?? FilterQuality.medium);
      final layer = tester.renderObject<RenderRepaintBoundary>(find.byKey(boundary));
      return (await tester.runAsync(() async {
        final image = await layer.toImage();
        try {
          final data = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
          return List<int>.generate(4, (i) => data.getUint32(i * 4));
        } finally {
          image.dispose();
        }
      }))!;
    }

    final implicit = await render();
    expect(implicit, await render(FilterQuality.medium));
    final low = await render(FilterQuality.low);
    expect(implicit, isNot(low));
    expect(implicit, [0xdfdfdfff, 0x000000ff, 0xdfdfdfff, 0x000000ff]);
    expect(low, [0x808080ff, 0x000000ff, 0x808080ff, 0x000000ff]);
  });
}
