import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('quarter turns preserve half-open pointer boundaries', (
    tester,
  ) async {
    final rotating = GlobalKey();
    RenderObject? original;
    for (final turns in [0, 1, 2, 3, -1]) {
      final seen = <Offset>[];
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 120,
              height: 90,
              child: Stack(
                children: [
                  Positioned(
                    left: 30,
                    top: 20,
                    child: RotatedBox(
                      key: rotating,
                      quarterTurns: turns,
                      child: Listener(
                        behavior: HitTestBehavior.opaque,
                        onPointerDown: (event) => seen.add(event.localPosition),
                        child: const SizedBox(width: 20, height: 30),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      final box = tester.renderObject<RenderBox>(find.byKey(rotating));
      original ??= box;
      expect(box, same(original));
      final w = turns.isOdd ? 30.0 : 20.0;
      final h = turns.isOdd ? 20.0 : 30.0;
      expect(box.size, Size(w, h));

      for (final (x, y) in <(double, double)>[
        (0, h / 2),
        (.25, h / 2),
        (w - .25, h / 2),
        (w, h / 2),
        (w / 2, 0),
        (w / 2, .25),
        (w / 2, h - .25),
        (w / 2, h),
        (0, 0),
        (.25, .25),
      ]) {
        final local = switch (turns % 4) {
          0 => Offset(x, y),
          1 => Offset(y, 30 - x),
          2 => Offset(20 - x, 30 - y),
          _ => Offset(20 - y, x),
        };
        final hit =
            x >= 0 &&
            x < w &&
            y >= 0 &&
            y < h &&
            local.dx >= 0 &&
            local.dx < 20 &&
            local.dy >= 0 &&
            local.dy < 30;
        seen.clear();
        await tester.tapAt(Offset(30 + x, 20 + y));
        if (hit) {
          expect(seen, hasLength(1), reason: 'turn $turns at ($x,$y)');
          expect(seen.single.dx, closeTo(local.dx, 1e-10));
          expect(seen.single.dy, closeTo(local.dy, 1e-10));
        } else {
          expect(seen, isEmpty, reason: 'turn $turns at ($x,$y)');
        }
      }
    }
  });
}
