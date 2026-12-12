import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A nested sliver builder replaces its render object for a new key', (
    WidgetTester tester,
  ) async {
    const firstKey = ValueKey<int>(1);
    const secondKey = ValueKey<int>(2);
    int calls = 0;
    Widget inner(BuildContext context, SliverConstraints constraints) {
      calls += 1;
      return const SliverToBoxAdapter(child: SizedBox(height: 100));
    }

    final SliverLayoutBuilder first = SliverLayoutBuilder(key: firstKey, builder: inner);
    final SliverLayoutBuilder second = SliverLayoutBuilder(key: secondKey, builder: inner);
    var replace = false;
    late StateSetter repaint;
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: StatefulBuilder(
          builder: (BuildContext context, StateSetter setState) {
            repaint = setState;
            return CustomScrollView(
              slivers: <Widget>[
                SliverLayoutBuilder(
                  builder: (BuildContext context, SliverConstraints constraints) {
                    return replace ? second : first;
                  },
                ),
              ],
            );
          },
        ),
      ),
    );

    final RenderObject original = tester.renderObject(find.byKey(firstKey));
    final int settled = calls;
    expect(settled, greaterThanOrEqualTo(1));

    repaint(() {});
    await tester.pump();
    expect(tester.renderObject(find.byKey(firstKey)), same(original));
    expect(calls, settled);

    repaint(() => replace = true);
    await tester.pump();
    expect(find.byKey(firstKey), findsNothing);
    expect(tester.renderObject(find.byKey(secondKey)), isNot(same(original)));
    expect(calls, greaterThan(settled));
  });
}
