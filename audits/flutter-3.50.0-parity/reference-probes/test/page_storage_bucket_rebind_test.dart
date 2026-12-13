import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a mounted scroll position saves to the new PageStorage bucket', (
    tester,
  ) async {
    final a = PageStorageBucket();
    final b = PageStorageBucket();
    final seed = ScrollController();
    final live = ScrollController();
    final freshA = ScrollController();
    final freshB = ScrollController();
    for (final controller in [seed, live, freshA, freshB]) {
      addTearDown(controller.dispose);
    }

    Widget view(PageStorageBucket bucket, ScrollController controller) {
      return Directionality(
        textDirection: TextDirection.ltr,
        child: PageStorage(
          bucket: bucket,
          child: KeyedSubtree(
            key: const PageStorageKey<String>('scroll viewport'),
            child: ListView(
              controller: controller,
              children: const [SizedBox(height: 2000)],
            ),
          ),
        ),
      );
    }

    await tester.pumpWidget(view(b, seed));
    seed.jumpTo(50);
    await tester.pumpWidget(const SizedBox.shrink());

    await tester.pumpWidget(view(a, live));
    live.jumpTo(200);
    await tester.pump();
    final old = live.position;
    await tester.pumpWidget(view(b, live));
    expect(live.position, same(old));
    expect(live.offset, 200);
    live.jumpTo(500);
    await tester.pump();
    await tester.pumpWidget(const SizedBox.shrink());

    await tester.pumpWidget(view(a, freshA));
    expect(freshA.offset, 200);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpWidget(view(b, freshB));
    expect(freshB.offset, 500);
  });

  testWidgets(
    'global reparenting changes the saved key chain, not the position',
    (tester) async {
      final a = PageStorageBucket();
      final b = PageStorageBucket();
      final live = ScrollController();
      final freshA = ScrollController();
      final freshB = ScrollController();
      for (final controller in [live, freshA, freshB]) {
        addTearDown(controller.dispose);
      }
      final global = GlobalKey();
      Widget list(ScrollController controller, [Key? key]) => ListView(
        key: key,
        controller: controller,
        children: const [SizedBox(height: 2000)],
      );
      final mounted = list(live, global);
      Widget pane(PageStorageBucket bucket, String address, Widget? child) =>
          SizedBox(
            width: 400,
            child: PageStorage(
              bucket: bucket,
              child: KeyedSubtree(
                key: PageStorageKey<String>(address),
                child: child ?? const SizedBox.shrink(),
              ),
            ),
          );
      Widget scene(Widget? left, Widget? right) => Directionality(
        textDirection: TextDirection.ltr,
        child: Row(
          children: [
            pane(a, 'left scroll', left),
            pane(b, 'right scroll', right),
          ],
        ),
      );
      await tester.pumpWidget(scene(mounted, null));
      live.jumpTo(200);
      await tester.pump();
      final position = live.position;
      final element = tester.element(find.byKey(global));
      await tester.pumpWidget(scene(null, mounted));
      expect(tester.element(find.byKey(global)), same(element));
      // Scrollable may replace a position on inherited reparenting even
      // though the globally keyed list retains its state and live pixels.
      expect(live.position, isNot(same(position)));
      expect(live.offset, 200);
      live.jumpTo(500);
      await tester.pump();
      await tester.pumpWidget(scene(list(freshA), list(freshB)));
      expect(freshA.offset, 200);
      expect(freshB.offset, 500);
    },
  );
}
