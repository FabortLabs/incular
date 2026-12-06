import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> mountNested(
  WidgetTester tester,
  ScrollController outer,
  ScrollController inner,
  Axis axis, {
  bool reverse = false,
  ScrollPhysics physics = const ClampingScrollPhysics(),
}) => tester.pumpWidget(
  Directionality(
    textDirection: TextDirection.ltr,
    child: Align(
      alignment: Alignment.topLeft,
      child: SizedBox.square(
        dimension: 200,
        child: SingleChildScrollView(
          controller: outer,
          scrollDirection: axis,
          reverse: reverse,
          physics: physics,
          child: Stack(
            children: [
              const SizedBox.square(dimension: 350),
              SizedBox.square(
                dimension: 150,
                child: SingleChildScrollView(
                  controller: inner,
                  physics: const ClampingScrollPhysics(),
                  child: const SizedBox(width: 150, height: 300),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  ),
);

void main() {
  testWidgets(
    'A live vertical child drag does not cross into a reoriented parent',
    (tester) async {
      final outer = ScrollController();
      final inner = ScrollController(initialScrollOffset: 140);
      addTearDown(outer.dispose);
      addTearDown(inner.dispose);
      Future<void> mount(Axis axis) => mountNested(tester, outer, inner, axis);

      await mount(Axis.vertical);
      final gesture = await tester.startGesture(const Offset(90, 70));
      await gesture.moveBy(const Offset(0, -22));
      await tester.pump(const Duration(milliseconds: 20));
      await gesture.moveBy(const Offset(0, -22));
      await tester.pump(const Duration(milliseconds: 20));
      expect(inner.offset, 150);
      expect(
        outer.offset,
        0,
        reason: 'Independent Flutter scrollables do not share the overflow',
      );
      final innerPosition = inner.position;
      expect(innerPosition.isScrollingNotifier.value, isTrue);

      await mount(Axis.horizontal);
      expect(inner.position, same(innerPosition));
      expect(innerPosition.isScrollingNotifier.value, isTrue);
      final horizontalOffset = outer.offset;
      await gesture.moveBy(const Offset(0, -22));
      await tester.pump(const Duration(milliseconds: 20));
      expect(outer.offset, horizontalOffset);

      await gesture.moveBy(const Offset(0, 25));
      await tester.pump(const Duration(milliseconds: 20));
      expect(inner.offset, 125, reason: 'The original inner drag still moves');
      await gesture.cancel();
      await tester.pump();

      final fresh = await tester.startGesture(const Offset(90, 70));
      await fresh.moveBy(const Offset(-25, 0));
      await tester.pump(const Duration(milliseconds: 20));
      await fresh.moveBy(const Offset(-25, 0));
      await tester.pump(const Duration(milliseconds: 20));
      expect(outer.offset, horizontalOffset + 25);
      await fresh.cancel();
    },
  );

  for (final restoreOldAxis in [false, true]) {
    testWidgets(
      'Pending horizontal parent drag cannot cross an axis change (restore: $restoreOldAxis)',
      (tester) async {
        final outer = ScrollController();
        final inner = ScrollController();
        addTearDown(outer.dispose);
        addTearDown(inner.dispose);
        Future<void> mount(Axis axis) =>
            mountNested(tester, outer, inner, axis);

        await mount(Axis.horizontal);
        final old = await tester.startGesture(const Offset(90, 70));
        await mount(Axis.vertical);
        if (restoreOldAxis) {
          await mount(Axis.horizontal);
        }
        final offset = outer.offset;
        await old.moveBy(const Offset(-25, 0));
        await tester.pump(const Duration(milliseconds: 20));
        await old.moveBy(const Offset(-25, 0));
        await tester.pump(const Duration(milliseconds: 20));
        expect(outer.offset, offset);
        expect(inner.offset, 0);
        await old.up();
        await tester.pump();
        expect(outer.position.isScrollingNotifier.value, isFalse);

        if (restoreOldAxis) {
          final fresh = await tester.startGesture(const Offset(90, 70));
          await fresh.moveBy(const Offset(-25, 0));
          await tester.pump(const Duration(milliseconds: 20));
          await fresh.moveBy(const Offset(-25, 0));
          await tester.pump(const Duration(milliseconds: 20));
          expect(outer.offset, offset + 25);
          await fresh.cancel();
        }
      },
    );
  }

  testWidgets(
    'A directly dragged outer viewport uses its new reverse direction',
    (tester) async {
      final outer = ScrollController(initialScrollOffset: 40);
      final inner = ScrollController();
      addTearDown(outer.dispose);
      addTearDown(inner.dispose);
      Future<void> mount(bool reverse) =>
          mountNested(tester, outer, inner, Axis.vertical, reverse: reverse);
      await mount(false);

      // This pointer starts outside the inner viewport's horizontal bounds.
      final gesture = await tester.startGesture(const Offset(180, 70));
      await gesture.moveBy(const Offset(0, -22));
      await tester.pump(const Duration(milliseconds: 20));
      await gesture.moveBy(const Offset(0, -22));
      await tester.pump(const Duration(milliseconds: 20));
      expect(outer.offset, 84);
      final position = outer.position;
      expect(position.isScrollingNotifier.value, isTrue);

      await mount(true);
      expect(outer.position, same(position));
      expect(position.isScrollingNotifier.value, isTrue);
      await gesture.moveBy(const Offset(0, -8));
      await tester.pump(const Duration(milliseconds: 20));
      expect(outer.offset, 76);

      await mount(false);
      await gesture.moveBy(const Offset(0, -8));
      await tester.pump(const Duration(milliseconds: 20));
      expect(outer.offset, 84);
      expect(inner.offset, 0);
      await gesture.cancel();
    },
  );

  testWidgets('Disabling a dragged viewport retires the old contact', (
    tester,
  ) async {
    final outer = ScrollController(initialScrollOffset: 40);
    final inner = ScrollController();
    addTearDown(outer.dispose);
    addTearDown(inner.dispose);
    Future<void> mount(ScrollPhysics physics) =>
        mountNested(tester, outer, inner, Axis.vertical, physics: physics);
    const enabled = ClampingScrollPhysics();
    const disabled = NeverScrollableScrollPhysics(parent: enabled);
    await mount(enabled);

    final old = await tester.startGesture(const Offset(180, 130));
    await old.moveBy(const Offset(0, -22));
    await tester.pump(const Duration(milliseconds: 20));
    await old.moveBy(const Offset(0, -22));
    await tester.pump(const Duration(milliseconds: 20));
    expect(outer.offset, 84);
    expect(outer.position.isScrollingNotifier.value, isTrue);

    await mount(disabled);
    expect(outer.position.isScrollingNotifier.value, isFalse);
    await old.moveBy(const Offset(0, -22));
    await tester.pump(const Duration(milliseconds: 20));
    expect(outer.offset, 84);
    await mount(enabled);
    await old.moveBy(const Offset(0, -22));
    await tester.pump(const Duration(milliseconds: 20));
    expect(outer.offset, 84);
    await old.up();
    await tester.pump();
    expect(outer.position.isScrollingNotifier.value, isFalse);

    final fresh = await tester.startGesture(const Offset(180, 130));
    await fresh.moveBy(const Offset(0, -22));
    await tester.pump(const Duration(milliseconds: 20));
    await fresh.moveBy(const Offset(0, -22));
    await tester.pump(const Duration(milliseconds: 20));
    expect(outer.offset, 128);
    expect(inner.offset, 0);
    await fresh.cancel();
  });
}
