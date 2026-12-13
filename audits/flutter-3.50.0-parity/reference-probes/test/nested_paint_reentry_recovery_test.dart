import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Box extends LeafRenderObjectWidget {
  const _Box(this.recurses, this.color, {super.key});
  final bool recurses;
  final Color color;

  @override
  _PaintBox createRenderObject(BuildContext context) =>
      _PaintBox(recurses, color);

  @override
  void updateRenderObject(BuildContext context, _PaintBox renderObject) {
    renderObject
      ..recurses = recurses
      ..color = color
      ..markNeedsPaint();
  }
}

class _PaintBox extends RenderBox {
  _PaintBox(this.recurses, this.color);

  bool recurses;
  Color color;

  @override
  void performLayout() {
    size = constraints.constrain(const Size(30, 20));
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    if (recurses) {
      context.paintChild(this, offset);
      return;
    }
    context.canvas.drawRect(offset & size, Paint()..color = color);
  }
}

void main() {
  testWidgets('a corrected child replaces its picture after paint reentry', (
    tester,
  ) async {
    const white = Color(0xffffffff);
    const red = Color(0xffbe141e);
    const blue = Color(0xff1e3cbe);
    const target = ValueKey('target');
    final capture = GlobalKey();
    Widget scene(bool recurses, Color color) => Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: RepaintBoundary(
          key: capture,
          child: SizedBox(
            width: 100,
            height: 40,
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                RepaintBoundary(child: _Box(recurses, color, key: target)),
                const RepaintBoundary(
                  child: SizedBox(
                    width: 20,
                    height: 20,
                    child: ColoredBox(color: blue),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    Future<Uint8List> pixels() async {
      final render = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(capture),
      );
      return (await tester.runAsync(() async {
        final image = await render.toImage();
        try {
          final data = await image.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          );
          return data!.buffer.asUint8List();
        } finally {
          image.dispose();
        }
      }))!;
    }

    List<int> sample(Uint8List rgba, int x) =>
        rgba.sublist((10 * 100 + x) * 4, (10 * 100 + x) * 4 + 4);

    await tester.pumpWidget(scene(false, white));
    final targetRender = tester.renderObject(find.byKey(target));
    final initial = await pixels();
    expect(sample(initial, 5), [255, 255, 255, 255]);
    expect(sample(initial, 35), [30, 60, 190, 255]);

    await tester.pumpWidget(scene(true, red));
    final failure = tester.takeException();
    expect(failure, isA<FlutterError>());
    expect(
      failure.toString(),
      contains('Tried to paint a RenderObject reentrantly'),
    );

    await tester.pumpWidget(scene(false, red));
    expect(tester.takeException(), isNull);
    expect(tester.renderObject(find.byKey(target)), same(targetRender));
    final corrected = await pixels();
    expect(sample(corrected, 5), [190, 20, 30, 255]);
    expect(sample(corrected, 35), [30, 60, 190, 255]);
    expect(sample(corrected, 55), [0, 0, 0, 0]);
  });
}
