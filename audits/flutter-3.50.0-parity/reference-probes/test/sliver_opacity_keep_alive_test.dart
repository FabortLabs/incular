import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Row extends StatefulWidget {
  const _Row({super.key, required this.keep});

  final ValueNotifier<bool> keep;

  @override
  State<_Row> createState() => _RowState();
}

class _RowState extends State<_Row> with AutomaticKeepAliveClientMixin<_Row> {
  @override
  bool get wantKeepAlive => widget.keep.value;

  @override
  void initState() {
    super.initState();
    widget.keep.addListener(updateKeepAlive);
  }

  @override
  void dispose() {
    widget.keep.removeListener(updateKeepAlive);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return Semantics(
      label: 'retained opacity row',
      child: const SizedBox.expand(),
    );
  }
}

void main() {
  for (final kind in ['static', 'transition', 'implicit']) {
    testWidgets(
      'a sliver opacity wrapper preserves automatic keep-alive for $kind',
      (tester) async {
        final keep = ValueNotifier(true);
        final scroll = ScrollController();
        final key = GlobalKey<_RowState>();
        addTearDown(keep.dispose);
        addTearDown(scroll.dispose);
        final list = SliverFixedExtentList.builder(
          itemExtent: 40,
          itemCount: 30,
          itemBuilder: (_, index) =>
              index == 0 ? _Row(key: key, keep: keep) : const SizedBox.expand(),
        );
        final sliver = switch (kind) {
          'static' => SliverOpacity(opacity: 0.5, sliver: list),
          'transition' => SliverFadeTransition(
            opacity: const AlwaysStoppedAnimation(0.5),
            sliver: list,
          ),
          _ => SliverAnimatedOpacity(
            opacity: 0.5,
            duration: const Duration(milliseconds: 100),
            sliver: list,
          ),
        };
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 100,
                height: 120,
                child: CustomScrollView(
                  controller: scroll,
                  cacheExtent: 0,
                  slivers: [sliver],
                ),
              ),
            ),
          ),
        );
        final state = key.currentState!;
        scroll.jumpTo(320);
        await tester.pump();
        expect(key.currentState, same(state));
        expect(find.bySemanticsLabel('retained opacity row'), findsNothing);

        scroll.jumpTo(0);
        await tester.pump();
        expect(key.currentState, same(state));
        scroll.jumpTo(320);
        await tester.pump();
        keep.value = false;
        await tester.pump();
        expect(state.mounted, isFalse);
        expect(scroll.offset, 320);
        scroll.jumpTo(0);
        await tester.pump();
        expect(key.currentState, isNot(same(state)));
      },
    );
  }
}
