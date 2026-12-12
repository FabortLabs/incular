import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'two_dimensional_utils.dart';

void main() {
  for (final incomingFirst in [false, true]) {
    testWidgets('A fading grid keeps its own positions ($incomingFirst)', (
      tester,
    ) async {
      const before = ValueKey('before');
      const after = ValueKey('after');
      final primary = ScrollController();
      addTearDown(primary.dispose);
      final delegate = TwoDimensionalChildBuilderDelegate(
        builder: (_, _) => const SizedBox.square(dimension: 200),
        maxXIndex: 99,
        maxYIndex: 99,
      );
      addTearDown(delegate.dispose);
      Widget scene(Key key) => Directionality(
        textDirection: TextDirection.ltr,
        child: PrimaryScrollController(
          controller: primary,
          child: AnimatedSwitcher(
            duration: const Duration(milliseconds: 500),
            layoutBuilder: incomingFirst
                ? (current, outgoing) => Stack(
                    alignment: Alignment.center,
                    children: [if (current != null) current, ...outgoing],
                  )
                : AnimatedSwitcher.defaultLayoutBuilder,
            child: SimpleBuilderTableView(
              key: key,
              primary: true,
              delegate: delegate,
            ),
          ),
        ),
      );
      TwoDimensionalScrollableState state(Key key) =>
          tester.state<TwoDimensionalScrollableState>(
            find.descendant(
              of: find.byKey(key),
              matching: find.byType(TwoDimensionalScrollable),
            ),
          );

      await tester.pumpWidget(scene(before));
      final old = state(before);
      old.verticalScrollable.position.jumpTo(120);
      old.horizontalScrollable.position.jumpTo(61);
      await tester.pump();

      await tester.pumpWidget(scene(after));
      expect(state(before), same(old));
      final current = state(after);
      expect(primary.positions, hasLength(2));
      expect(current.verticalScrollable.position.pixels, 0);
      expect(old.verticalScrollable.position.pixels, 120);
      expect(old.horizontalScrollable.position.pixels, 61);
      current.verticalScrollable.position.jumpTo(220);
      await tester.pump(const Duration(milliseconds: 16));
      expect(old.verticalScrollable.position.pixels, 120);
      expect(current.verticalScrollable.position.pixels, 220);
      await tester.pump(const Duration(milliseconds: 600));
      expect(find.byKey(before), findsNothing);
      expect(primary.positions, hasLength(1));
      expect(primary.position.pixels, 220);
    });
  }
}
