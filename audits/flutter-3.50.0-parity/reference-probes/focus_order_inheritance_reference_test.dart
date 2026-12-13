import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Traversal order lookup gets live values without subscribing', (
    WidgetTester tester,
  ) async {
    final rebuildChild = ValueNotifier<int>(0);
    addTearDown(rebuildChild.dispose);
    final seen = <double>[];
    late StateSetter update;
    var order = 5.0;
    final consumer = ValueListenableBuilder<int>(
      valueListenable: rebuildChild,
      builder: (context, _, _) {
        seen.add((FocusTraversalOrder.of(context) as NumericFocusOrder).order);
        return const SizedBox();
      },
    );
    await tester.pumpWidget(
      StatefulBuilder(
        builder: (context, setState) {
          update = setState;
          return FocusTraversalOrder(
            order: NumericFocusOrder(order),
            child: consumer,
          );
        },
      ),
    );
    expect(seen, [5.0]);
    update(() => order = 1.0);
    await tester.pump();
    expect(seen, [5.0]);
    rebuildChild.value++;
    await tester.pump();
    expect(seen, [5.0, 1.0]);
  });

  testWidgets('Named focus order reaches descendants below wrappers', (
    WidgetTester tester,
  ) async {
    final first = FocusNode();
    final second = FocusNode();
    addTearDown(first.dispose);
    addTearDown(second.dispose);
    Widget ordered(FocusNode node, double order) {
      return FocusTraversalOrder(
        order: NumericFocusOrder(order),
        child: Builder(
          builder: (context) {
            return Focus(
              focusNode: node,
              child: const SizedBox.square(dimension: 100),
            );
          },
        ),
      );
    }

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: FocusTraversalGroup(
          policy: OrderedTraversalPolicy(),
          child: FocusScope(
            child: Column(
              children: [ordered(first, 2.0), ordered(second, 1.0)],
            ),
          ),
        ),
      ),
    );
    first.nextFocus();
    await tester.pump();
    expect(second.hasPrimaryFocus, true);
    expect(first.hasFocus, false);
    second.nextFocus();
    await tester.pump();
    expect(first.hasPrimaryFocus, true);
    expect(second.hasFocus, false);
  });
}
