import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('one discrete scroll signal has only one claimant', (
    tester,
  ) async {
    final inner = ScrollController();
    final outer = ScrollController();
    addTearDown(inner.dispose);
    addTearDown(outer.dispose);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          controller: outer,
          slivers: [
            SliverToBoxAdapter(
              child: SizedBox(
                height: 300,
                child: CustomScrollView(
                  controller: inner,
                  slivers: const [
                    SliverToBoxAdapter(child: SizedBox(height: 2000)),
                  ],
                ),
              ),
            ),
            const SliverToBoxAdapter(child: SizedBox(height: 2000)),
          ],
        ),
      ),
    );
    inner.jumpTo(inner.position.maxScrollExtent - 10);
    await tester.pump();
    const event = PointerScrollEvent(
      position: Offset(400, 150),
      scrollDelta: Offset(0, 30),
    );
    await tester.sendEventToBinding(event);
    expect(inner.offset, inner.position.maxScrollExtent);
    expect(outer.offset, 0);
    await tester.pump();
    await tester.sendEventToBinding(event);
    expect(outer.offset, 30);
  });

  testWidgets('a diagonal signal does not donate its unused axis', (
    tester,
  ) async {
    final inner = ScrollController();
    final outer = ScrollController();
    addTearDown(inner.dispose);
    addTearDown(outer.dispose);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListView(
          controller: outer,
          children: [
            SizedBox(
              height: 200,
              child: ListView(
                controller: inner,
                scrollDirection: Axis.horizontal,
                children: const [SizedBox(width: 1000, height: 200)],
              ),
            ),
            const SizedBox(height: 1000),
          ],
        ),
      ),
    );
    final responses = <bool>[];
    for (final delta in [
      const Offset(20, -20),
      const Offset(20, 20),
      const Offset(0, -20),
    ]) {
      await tester.sendEventToBinding(
        PointerScrollEvent(
          position: const Offset(400, 100),
          scrollDelta: delta,
          onRespond: ({required bool allowPlatformDefault}) =>
              responses.add(allowPlatformDefault),
        ),
      );
    }
    expect(inner.offset, 40);
    expect(outer.offset, 0);
    expect(responses, <bool>[false, false, true]);
  });
}
