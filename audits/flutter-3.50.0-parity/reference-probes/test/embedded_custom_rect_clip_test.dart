import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _ViewController extends PlatformViewController {
  @override
  final int viewId = 3;
  @override
  Future<void> dispatchPointerEvent(PointerEvent event) async {}
  @override
  Future<void> clearFocus() async {}
  @override
  Future<void> dispose() async {}
}

class _WindowClip extends CustomClipper<Rect> {
  const _WindowClip(this.left);
  final double left;
  @override
  Rect getClip(Size size) =>
      Rect.fromLTWH(left, 10, size.width / 2, size.height - 20);
  @override
  bool shouldReclip(_WindowClip oldClipper) => left != oldClipper.left;
}

void main() {
  testWidgets(
    'Platform surface composition follows the custom rectangular paint clip',
    (WidgetTester tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(200, 120);
      addTearDown(tester.view.reset);
      final controller = _ViewController();
      Widget build(double left, Clip clip) => ClipRect(
        clipper: _WindowClip(left),
        clipBehavior: clip,
        child: PlatformViewSurface(
          controller: controller,
          hitTestBehavior: PlatformViewHitTestBehavior.opaque,
          gestureRecognizers: const {},
        ),
      );
      final surface = find.byType(PlatformViewSurface);
      RenderObject? mounted;
      for (final (left, clip, expected) in [
        (20.0, Clip.hardEdge, const Rect.fromLTWH(20, 10, 100, 100)),
        (60.0, Clip.hardEdge, const Rect.fromLTWH(60, 10, 100, 100)),
        (60.0, Clip.none, null),
        (20.0, Clip.hardEdge, const Rect.fromLTWH(20, 10, 100, 100)),
      ]) {
        await tester.pumpWidget(build(left, clip));
        final render = tester.renderObject(surface);
        mounted ??= render;
        expect(render, same(mounted));
        final viewLayer = tester.layers.whereType<PlatformViewLayer>().single;
        expect(viewLayer.viewId, controller.viewId);
        expect(viewLayer.rect, const Rect.fromLTWH(0, 0, 200, 120));
        Layer? parent = viewLayer.parent;
        while (parent != null && parent is! ClipRectLayer) {
          parent = parent.parent;
        }
        expect((parent as ClipRectLayer?)?.clipRect, expected);
      }
    },
  );
}
