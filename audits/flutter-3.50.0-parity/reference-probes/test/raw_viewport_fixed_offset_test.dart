import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A fixed raw viewport retains pixels beyond the content range', (
    tester,
  ) async {
    final active = ValueNotifier<ViewportOffset>(ViewportOffset.zero());
    addTearDown(active.dispose);
    final first = GlobalKey();
    final second = GlobalKey();
    final viewportKey = GlobalKey();
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ValueListenableBuilder<ViewportOffset>(
          valueListenable: active,
          builder: (_, value, _) => Viewport(
            key: viewportKey,
            offset: value,
            slivers: [
              SliverToBoxAdapter(child: SizedBox(key: first, height: 400)),
              SliverToBoxAdapter(child: SizedBox(key: second, height: 400)),
            ],
          ),
        ),
      ),
    );
    final view = tester.renderObject<RenderViewport>(find.byKey(viewportKey));
    final a = tester.renderObject<RenderBox>(find.byKey(first));
    final b = tester.renderObject<RenderBox>(find.byKey(second));
    expect(view.size, const Size(800, 600));
    expect(a.localToGlobal(Offset.zero).dy, 0);
    expect(b.localToGlobal(Offset.zero).dy, 400);
    final fixed = ViewportOffset.fixed(900);
    active.value = fixed;
    await tester.pump();
    expect(tester.renderObject(find.byKey(viewportKey)), same(view));
    expect(fixed.pixels, 900);
    expect(a.localToGlobal(Offset.zero).dy, -900);
    expect(b.localToGlobal(Offset.zero).dy, -500);

    fixed.jumpTo(12);
    await fixed.animateTo(
      12,
      duration: const Duration(milliseconds: 100),
      curve: Curves.linear,
    );
    expect(fixed.pixels, 900);
    expect(fixed.allowImplicitScrolling, isFalse);
    fixed.correctBy(10);
    expect(fixed.pixels, 910);
  });

  testWidgets(
    'Empty expanding and shrink-wrapping viewports keep fixed pixels',
    (tester) async {
      for (final shrink in [false, true]) {
        final fixed = ViewportOffset.fixed(900);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: shrink
                ? ShrinkWrappingViewport(offset: fixed)
                : Viewport(offset: fixed),
          ),
        );
        expect(fixed.pixels, 900);
        expect(
          tester.getSize(
            find.byType(shrink ? ShrinkWrappingViewport : Viewport),
          ),
          const Size(800, 600),
        );
      }
    },
  );

  testWidgets(
    'A fixed raw viewport does not publish a scroll position or affordance',
    (tester) async {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Viewport(
            offset: ViewportOffset.fixed(100),
            slivers: [
              for (final label in ['first', 'second'])
                SliverToBoxAdapter(
                  child: SizedBox(
                    height: 400,
                    child: Semantics(
                      label: label,
                      child: const SizedBox.expand(),
                    ),
                  ),
                ),
            ],
          ),
        ),
      );
      final labels = <String>[];
      void visit(SemanticsNode node) {
        final data = node.getSemanticsData();
        labels.add(data.label);
        expect(data.scrollPosition?.isFinite ?? false, isFalse);
        for (final action in [
          ui.SemanticsAction.scrollUp,
          ui.SemanticsAction.scrollDown,
          ui.SemanticsAction.scrollLeft,
          ui.SemanticsAction.scrollRight,
          ui.SemanticsAction.showOnScreen,
        ]) {
          expect(data.hasAction(action), isFalse);
        }
        node.visitChildren((child) {
          visit(child);
          return true;
        });
      }

      visit(tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!);
      expect(labels, containsAll(['first', 'second']));
    },
  );

  testWidgets(
    'Negative fixed offsets keep the leading gap on the physical leading edge',
    (tester) async {
      for (final direction in AxisDirection.values) {
        final horizontal =
            direction == AxisDirection.right || direction == AxisDirection.left;
        final reversed =
            direction == AxisDirection.up || direction == AxisDirection.left;
        final extent = horizontal ? 800.0 : 600.0;
        final fixed = ViewportOffset.fixed(-25);
        final first = GlobalKey();
        var hits = 0;
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Viewport(
              axisDirection: direction,
              crossAxisDirection: horizontal
                  ? AxisDirection.down
                  : AxisDirection.right,
              offset: fixed,
              slivers: [
                SliverToBoxAdapter(
                  child: Listener(
                    key: first,
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: (_) => hits++,
                    child: horizontal
                        ? const SizedBox(width: 400)
                        : const SizedBox(height: 400),
                  ),
                ),
              ],
            ),
          ),
        );
        final root = tester.renderObject<RenderBox>(find.byKey(first));
        final start = reversed ? extent - 425 : 25.0;
        expect(
          root.localToGlobal(Offset.zero),
          horizontal ? Offset(start, 0) : Offset(0, start),
        );
        expect(fixed.pixels, -25);

        final outside = reversed ? extent - 24.5 : 24.5;
        final inside = reversed ? extent - 25.5 : 25.5;
        await tester.tapAt(
          horizontal ? Offset(outside, 100) : Offset(100, outside),
        );
        expect(hits, 0);
        await tester.tapAt(
          horizontal ? Offset(inside, 100) : Offset(100, inside),
        );
        expect(hits, 1);
      }
    },
  );

  testWidgets(
    'A fixed viewport combines a named center with a fractional anchor',
    (tester) async {
      const port = ValueKey('port');
      const center = ValueKey('center sliver');
      final keys = [GlobalKey(), GlobalKey(), GlobalKey()];
      final position = ViewportOffset.fixed(-25.0);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Viewport(
            key: port,
            offset: position,
            center: center,
            anchor: 0.5,
            slivers: [
              SliverToBoxAdapter(child: SizedBox(key: keys[0], height: 100)),
              SliverToBoxAdapter(
                key: center,
                child: SizedBox(key: keys[1], height: 150),
              ),
              SliverToBoxAdapter(child: SizedBox(key: keys[2], height: 200)),
            ],
          ),
        ),
      );
      final view = tester.renderObject<RenderViewport>(find.byKey(port));
      expect(view.axisDirection, AxisDirection.down);
      expect(view.crossAxisDirection, AxisDirection.right);
      expect(view.anchor, 0.5);
      expect(position.pixels, -25);
      for (final (index, y) in [225.0, 325.0, 475.0].indexed) {
        expect(tester.getTopLeft(find.byKey(keys[index])), Offset(0, y));
      }
    },
  );
}
