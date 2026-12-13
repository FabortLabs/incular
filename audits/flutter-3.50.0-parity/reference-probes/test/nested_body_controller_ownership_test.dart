import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('only primary bodies share the outer scroll position', (tester) async {
    for (final (ownsController, primary, participates) in [
      (false, null, true),
      (false, true, true),
      (false, false, false),
      (true, null, false),
    ]) {
      final stateKey = GlobalKey<NestedScrollViewState>();
      final bodyKey = UniqueKey();
      final independent = ownsController ? ScrollController() : null;
      if (independent != null) {
        addTearDown(independent.dispose);
      }
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: NestedScrollView(
            key: stateKey,
            dragStartBehavior: DragStartBehavior.down,
            headerSliverBuilder: (_, _) => const [
              SliverToBoxAdapter(child: SizedBox(height: 100)),
            ],
            body: ListView(
              key: bodyKey,
              controller: independent,
              primary: primary,
              dragStartBehavior: DragStartBehavior.down,
              children: const [SizedBox(height: 1400, child: Placeholder())],
            ),
          ),
        ),
      );
      final state = stateKey.currentState!;
      final body = find.byKey(bodyKey);
      final position = tester.state<ScrollableState>(
        find.descendant(of: body, matching: find.byType(Scrollable)),
      ).position;
      expect(state.innerController.positions, hasLength(participates ? 1 : 0));
      if (independent != null) {
        expect(independent.position, same(position));
      }
      final gesture = await tester.startGesture(tester.getCenter(body));
      await gesture.moveBy(const Offset(0, -150));
      await tester.pump();
      expect(state.outerController.offset, participates ? 100 : 0);
      expect(position.pixels, participates ? 50 : 150);
      await gesture.up();
    }
  });
}
