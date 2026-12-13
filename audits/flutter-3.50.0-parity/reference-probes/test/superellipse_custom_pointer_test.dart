import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _InsetClipper extends CustomClipper<RSuperellipse> {
  _InsetClipper(this.left) : super(reclip: left);

  final ValueNotifier<double> left;

  @override
  RSuperellipse getClip(Size size) => RSuperellipse.fromRectAndRadius(
    Rect.fromLTWH(left.value, 10, 40, 30),
    const Radius.circular(12),
  );

  @override
  bool shouldReclip(_InsetClipper oldClipper) => oldClipper.left != left;
}

void main() {
  testWidgets('custom superellipse uses its outer rect for hits', (
    tester,
  ) async {
    final left = ValueNotifier(10.0);
    addTearDown(left.dispose);
    final clipper = _InsetClipper(left);
    final hits = <Offset>[];
    const key = ValueKey('listener');

    Widget scene(CustomClipper<RSuperellipse>? clipper, Clip mode) => Align(
      alignment: Alignment.topLeft,
      child: ClipRSuperellipse(
        borderRadius: BorderRadius.circular(12),
        clipBehavior: mode,
        clipper: clipper,
        child: RepaintBoundary(
          child: Listener(
            key: key,
            behavior: HitTestBehavior.opaque,
            onPointerDown: (event) => hits.add(event.localPosition),
            child: const SizedBox(width: 80, height: 60),
          ),
        ),
      ),
    );

    Future<void> contact(double x, double y, bool accepted) async {
      final point = Offset(x, y);
      await tester.tapAt(point);
      expect(hits, accepted ? [point] : isEmpty, reason: '$point');
      hits.clear();
    }

    await tester.pumpWidget(scene(null, Clip.antiAlias));
    final render = tester.renderObject(find.byKey(key));
    await contact(3, 3, true);
    await tester.pumpWidget(scene(clipper, Clip.antiAlias));
    expect(tester.renderObject(find.byKey(key)), same(render));
    expect(
      clipper.getClip(const Size(80, 60)).contains(const Offset(10, 10)),
      isFalse,
    );
    var layer = tester.layers.whereType<ClipRSuperellipseLayer>().single;
    expect(
      layer.clipRSuperellipse!.outerRect,
      const Rect.fromLTWH(10, 10, 40, 30),
    );
    await contact(10, 10, true); // Removed from paint, but not from input.
    await contact(9.75, 10, false);
    await contact(49.75, 39.75, true);
    await contact(50, 39.75, false);
    await contact(49.75, 40, false);

    left.value = 15;
    await tester.pump();
    layer = tester.layers.whereType<ClipRSuperellipseLayer>().single;
    expect(
      layer.clipRSuperellipse!.outerRect,
      const Rect.fromLTWH(15, 10, 40, 30),
    );
    await contact(10, 10, false);
    await contact(15, 10, true);

    await tester.pumpWidget(scene(clipper, Clip.none));
    expect(tester.layers.whereType<ClipRSuperellipseLayer>(), isEmpty);
    await contact(15, 10, true);
    await contact(14.75, 10, false);
    expect(tester.renderObject(find.byKey(key)), same(render));
  });
}
