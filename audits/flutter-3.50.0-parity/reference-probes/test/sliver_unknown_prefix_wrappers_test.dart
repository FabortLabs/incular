import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Wrapping a lazy sliver preserves its logical unknown extent', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    double? observed;

    Widget scene({required bool space}) => Directionality(
      textDirection: TextDirection.ltr,
      child: CustomScrollView(
        controller: controller,
        slivers: [
          const SliverToBoxAdapter(child: SizedBox(height: 150)),
          const SliverToBoxAdapter(child: SizedBox(height: 150)),
          SliverVisibility(
            visible: space,
            maintainState: true,
            sliver: SliverLayoutBuilder(
              builder: (_, __) => DecoratedSliver(
                decoration: const BoxDecoration(),
                sliver: SliverList.builder(
                  itemBuilder: (_, index) =>
                      index < 100 ? const SizedBox(height: 150) : null,
                ),
              ),
            ),
          ),
          SliverLayoutBuilder(
            builder: (_, constraints) {
              observed = constraints.precedingScrollExtent;
              return const SliverToBoxAdapter(child: SizedBox(height: 150));
            },
          ),
        ],
      ),
    );

    await tester.pumpWidget(scene(space: true));
    expect(observed, double.infinity);
    controller.jumpTo(14850);
    await tester.pumpAndSettle();
    expect(observed, 15300);
    await tester.pumpWidget(scene(space: false));
    await tester.pumpAndSettle();
    expect(observed, 300);
  });
}
