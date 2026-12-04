import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _CountedList extends SliverFixedExtentList {
  const _CountedList({required super.delegate, required super.itemExtent});

  @override
  _CountedRenderList createRenderObject(BuildContext context) =>
      _CountedRenderList(
        childManager: context as SliverMultiBoxAdaptorElement,
        itemExtent: itemExtent,
      );
}

class _CountedRenderList extends RenderSliverFixedExtentList {
  _CountedRenderList({
    required RenderSliverBoxChildManager childManager,
    required double itemExtent,
  }) : super(childManager: childManager, itemExtent: itemExtent);

  var layouts = 0;

  @override
  void performLayout() {
    layouts++;
    super.performLayout();
  }
}

void main() {
  testWidgets(
    'Enabling KeepAlive on a mounted row does not relayout the sliver',
    (tester) async {
      final keep = ValueNotifier(false);
      final controller = ScrollController();
      addTearDown(keep.dispose);
      addTearDown(controller.dispose);
      final key = GlobalKey();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox(
              width: 100,
              height: 100,
              child: CustomScrollView(
                controller: controller,
                scrollCacheExtent: const ScrollCacheExtent.pixels(0),
                slivers: [
                  _CountedList(
                    itemExtent: 50,
                    delegate: SliverChildBuilderDelegate(
                      (_, i) => i != 0
                          ? const SizedBox.expand()
                          : ValueListenableBuilder<bool>(
                              valueListenable: keep,
                              child: SizedBox.expand(key: key),
                              builder: (_, value, child) =>
                                  KeepAlive(keepAlive: value, child: child!),
                            ),
                      childCount: 40,
                      addAutomaticKeepAlives: false,
                      addRepaintBoundaries: false,
                      addSemanticIndexes: false,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      final row = key.currentContext;
      final render = tester.renderObject<_CountedRenderList>(
        find.byType(_CountedList),
      );
      final layouts = render.layouts;
      keep.value = true;
      await tester.pump();
      expect(render.layouts, layouts);
      expect(key.currentContext, same(row));

      controller.jumpTo(300);
      await tester.pump();
      expect(controller.offset, 300);
      expect(key.currentContext, same(row));
      final parkedLayouts = render.layouts;

      keep.value = false;
      await tester.pump();
      expect(render.layouts, greaterThan(parkedLayouts));
      expect(key.currentContext, isNull);
      expect(controller.offset, 300);
    },
  );
}
