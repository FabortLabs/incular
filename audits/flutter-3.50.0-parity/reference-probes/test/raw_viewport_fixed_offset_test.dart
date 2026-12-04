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
}
