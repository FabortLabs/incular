import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class ShortHeader extends SliverPersistentHeaderDelegate {
  ShortHeader(this.key, this.onTap);

  final Key key;
  final VoidCallback onTap;

  @override
  double get minExtent => 80;

  @override
  double get maxExtent => 200;

  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) {
    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: const SizedBox(height: 30),
    );
  }

  @override
  bool shouldRebuild(ShortHeader oldDelegate) => false;
}

void main() {
  testWidgets(
    'A scrolling persistent header keeps a short child and clips its hit extent',
    (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      final headerKey = GlobalKey();
      const bodyKey = ValueKey('body');
      var taps = 0;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            controller: controller,
            slivers: [
              SliverPersistentHeader(
                delegate: ShortHeader(headerKey, () => taps++),
              ),
              const SliverToBoxAdapter(
                child: SizedBox(key: bodyKey, height: 800),
              ),
            ],
          ),
        ),
      );
      final header = find.byKey(headerKey);
      final body = find.byKey(bodyKey);
      final element = tester.element(header);
      expect(tester.getRect(header), const Rect.fromLTRB(0, 0, 800, 30));
      expect(tester.getTopLeft(body).dy, 200);
      expect(controller.position.maxScrollExtent, 400);
      await tester.tapAt(const Offset(10, 10));
      await tester.tapAt(const Offset(10, 40));
      expect(taps, 1);

      controller.jumpTo(190);
      await tester.pump();
      expect(tester.element(header), same(element));
      expect(tester.getRect(header), const Rect.fromLTRB(0, -20, 800, 10));
      expect(tester.getTopLeft(body).dy, 10);
      expect(controller.position.maxScrollExtent, 400);
      await tester.tapAt(const Offset(10, 5));
      await tester.tapAt(const Offset(10, 15));
      expect(taps, 2);
    },
  );

  for (final (name, pinned, floating, top, tapCount) in [
    ('pinned', true, false, 0.0, 2),
    ('floating', false, true, -20.0, 1),
    ('floating-pinned', true, true, 0.0, 2),
  ]) {
    testWidgets('A $name persistent header keeps a short child near the end', (
      tester,
    ) async {
      final controller = ScrollController(initialScrollOffset: 190);
      addTearDown(controller.dispose);
      final headerKey = GlobalKey();
      const bodyKey = ValueKey('body');
      var taps = 0;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            controller: controller,
            slivers: [
              SliverPersistentHeader(
                delegate: ShortHeader(headerKey, () => taps++),
                pinned: pinned,
                floating: floating,
              ),
              const SliverToBoxAdapter(
                child: SizedBox(key: bodyKey, height: 800),
              ),
            ],
          ),
        ),
      );
      expect(tester.takeException(), isNull);
      expect(controller.offset, 190);
      expect(controller.position.maxScrollExtent, 400);
      expect(
        tester.getRect(find.byKey(headerKey)),
        Rect.fromLTWH(0, top, 800, 30),
      );
      expect(tester.getTopLeft(find.byKey(bodyKey)).dy, 10);
      await tester.tapAt(const Offset(10, 5));
      await tester.tapAt(const Offset(10, 20));
      await tester.tapAt(const Offset(10, 35));
      expect(taps, tapCount);
    });
  }
}
