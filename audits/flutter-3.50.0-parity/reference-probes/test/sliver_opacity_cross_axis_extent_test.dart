import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final axis in Axis.values) {
    testWidgets(
      'animated sliver opacity keeps its actual lane extent in $axis',
      (tester) async {
        const narrow = ValueKey<String>('narrow lane');
        const sibling = ValueKey<String>('sibling lane');
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox.square(
                dimension: 300,
                child: CustomScrollView(
                  scrollDirection: axis,
                  slivers: [
                    SliverCrossAxisGroup(
                      slivers: [
                        SliverAnimatedOpacity(
                          opacity: 0.5,
                          duration: const Duration(milliseconds: 100),
                          sliver: const SliverConstrainedCrossAxis(
                            maxExtent: 100,
                            sliver: SliverToBoxAdapter(
                              child: SizedBox.square(
                                key: narrow,
                                dimension: 40,
                              ),
                            ),
                          ),
                        ),
                        const SliverToBoxAdapter(
                          child: SizedBox.square(key: sibling, dimension: 40),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
        expect(
          tester.getRect(find.byKey(narrow)),
          axis == Axis.vertical
              ? const Rect.fromLTWH(0, 0, 100, 40)
              : const Rect.fromLTWH(0, 0, 40, 100),
        );
        expect(
          tester.getRect(find.byKey(sibling)),
          axis == Axis.vertical
              ? const Rect.fromLTWH(100, 0, 150, 40)
              : const Rect.fromLTWH(0, 100, 40, 150),
        );
      },
    );
  }
}
