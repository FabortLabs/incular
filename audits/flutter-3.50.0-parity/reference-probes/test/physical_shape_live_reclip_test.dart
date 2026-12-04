import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _MovingOutline extends CustomClipper<Path> {
  _MovingOutline(this.left) : super(reclip: left);

  final ValueListenable<double> left;

  @override
  Path getClip(Size size) =>
      Path()..addRect(Rect.fromLTWH(left.value, 0, 20, size.height));

  @override
  bool shouldReclip(_MovingOutline oldClipper) =>
      !identical(left, oldClipper.left);
}

void main() {
  testWidgets(
    'A reclip notification moves physical paint and hits without rebuilding the child',
    (tester) async {
      final left = ValueNotifier(0.0);
      addTearDown(left.dispose);
      final clipper = _MovingOutline(left);
      final captureKey = GlobalKey();
      final childKey = GlobalKey();
      var hits = 0;
      await tester.pumpWidget(
        Center(
          child: SizedBox(
            width: 60,
            height: 40,
            child: RepaintBoundary(
              key: captureKey,
              child: PhysicalShape(
                clipper: clipper,
                color: const Color(0xff0000ff),
                clipBehavior: Clip.hardEdge,
                child: Listener(
                  key: childKey,
                  behavior: HitTestBehavior.opaque,
                  onPointerDown: (_) => hits++,
                  child: const SizedBox.expand(),
                ),
              ),
            ),
          ),
        ),
      );
      final physical = tester.renderObject<RenderPhysicalShape>(
        find.byType(PhysicalShape),
      );
      final child = tester.renderObject(find.byKey(childKey));

      Future<List<int>> sample(int x) async {
        final capture = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(captureKey),
        );
        return (await tester.runAsync(() async {
          final image = await capture.toImage();
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          final index = (20 * image.width + x) * 4;
          final sample = [for (int i = 0; i < 4; i++) data.getUint8(index + i)];
          image.dispose();
          return sample;
        }))!;
      }

      final origin = tester.getTopLeft(find.byKey(captureKey));
      expect(await sample(10), [0, 0, 255, 255]);
      expect(await sample(50), [0, 0, 0, 0]);
      await tester.tapAt(origin + const Offset(10, 20));
      await tester.tapAt(origin + const Offset(50, 20));
      expect(hits, 1);

      left.value = 40;
      expect(physical.debugNeedsLayout, isFalse);
      expect(physical.debugNeedsPaint, isTrue);
      await tester.pump();
      expect(tester.renderObject(find.byKey(childKey)), same(child));
      expect(physical.clipper, same(clipper));
      expect(await sample(10), [0, 0, 0, 0]);
      expect(await sample(50), [0, 0, 255, 255]);
      await tester.tapAt(origin + const Offset(10, 20));
      expect(hits, 1);
      await tester.tapAt(origin + const Offset(50, 20));
      expect(hits, 2);
    },
  );
}
