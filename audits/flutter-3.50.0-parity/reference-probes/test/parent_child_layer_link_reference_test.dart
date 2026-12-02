import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a live follower follows a link from parent to child and back', (
    tester,
  ) async {
    final moving = LayerLink();
    final spareOuter = LayerLink();
    final spareInner = LayerLink();
    const marker = ValueKey<String>('marker');
    var taps = 0;

    for (final (toInner, x, y, leaderSize) in <(bool, double, double, Size?)>[
      (false, 30, 40, const Size(65, 50)),
      (true, 54, 58, const Size(20, 20)),
      // The child's later link update clears the previous link's size.
      // Its current leader and top-left follower should still be valid.
      (false, 30, 40, null),
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Stack(
            children: [
              Positioned(
                left: 30,
                top: 40,
                child: CompositedTransformTarget(
                  link: toInner ? spareOuter : moving,
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(24, 18, 21, 12),
                    child: CompositedTransformTarget(
                      link: toInner ? moving : spareInner,
                      child: const SizedBox.square(dimension: 20),
                    ),
                  ),
                ),
              ),
              Positioned.fill(
                child: Align(
                  alignment: Alignment.topLeft,
                  child: CompositedTransformFollower(
                    link: moving,
                    showWhenUnlinked: false,
                    child: GestureDetector(
                      key: marker,
                      behavior: HitTestBehavior.opaque,
                      onTap: () => taps++,
                      child: const SizedBox.square(dimension: 8),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      );
      expect(tester.takeException(), isNull);
      expect(moving.leaderSize, leaderSize, reason: "leader at ($x, $y)");
      expect(moving.leader, isNotNull);
      expect(spareOuter.leader != null, toInner);
      expect(spareInner.leader != null, !toInner);
      expect(tester.getRect(find.byKey(marker)), Rect.fromLTWH(x, y, 8, 8));
      final before = taps;
      await tester.tapAt(Offset(x + 4, y + 4));
      expect(taps, before + 1);
    }
  });
}
