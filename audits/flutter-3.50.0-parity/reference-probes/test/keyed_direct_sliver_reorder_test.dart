import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Direct keyed slivers keep their render objects when reordered', (
    WidgetTester tester,
  ) async {
    final firstKey = GlobalKey();
    final secondKey = GlobalKey();
    int leftCalls = 0;
    int rightCalls = 0;
    final SliverLayoutBuilder first = SliverLayoutBuilder(
      key: firstKey,
      builder: (BuildContext context, SliverConstraints constraints) {
        leftCalls++;
        return const SliverToBoxAdapter(child: SizedBox.shrink());
      },
    );
    final SliverLayoutBuilder second = SliverLayoutBuilder(
      key: secondKey,
      builder: (BuildContext context, SliverConstraints constraints) {
        rightCalls++;
        return const SliverToBoxAdapter(child: SizedBox.shrink());
      },
    );
    bool reverse = false;
    late StateSetter rebuild;
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: StatefulBuilder(
          builder: (BuildContext context, StateSetter setState) {
            rebuild = setState;
            return CustomScrollView(slivers: reverse ? [second, first] : [first, second]);
          },
        ),
      ),
    );
    final RenderObject left = firstKey.currentContext!.findRenderObject()!;
    final RenderObject right = secondKey.currentContext!.findRenderObject()!;
    final initial = (leftCalls, rightCalls);
    expect(initial.$1, greaterThanOrEqualTo(1));
    expect(initial.$2, greaterThanOrEqualTo(1));

    rebuild(() => reverse = true);
    await tester.pump();

    expect(firstKey.currentContext!.findRenderObject()!, same(left));
    expect(secondKey.currentContext!.findRenderObject()!, same(right));
    expect((leftCalls, rightCalls), initial);
  });
}
