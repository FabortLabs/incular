import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'dry OverflowBar switches at the exact fitting width without moving children',
    (tester) async {
      const exact = BoxConstraints(maxWidth: 164, maxHeight: 400);
      const narrow = BoxConstraints(maxWidth: 163.75, maxHeight: 400);
      const barKey = ValueKey('bar');
      const keys = [ValueKey(0), ValueKey(1), ValueKey(2)];

      for (final aligned in [false, true]) {
        Widget frame(BoxConstraints bounds) => Center(
          child: ConstrainedBox(
            constraints: bounds,
            child: OverflowBar(
              key: barKey,
              textDirection: TextDirection.ltr,
              spacing: 10,
              overflowSpacing: 3,
              alignment: aligned ? MainAxisAlignment.center : null,
              children: [
                SizedBox.square(key: keys[0], dimension: 48),
                SizedBox.square(key: keys[1], dimension: 64),
                SizedBox.square(key: keys[2], dimension: 32),
              ],
            ),
          ),
        );
        await tester.pumpWidget(
          frame(const BoxConstraints(maxWidth: 200, maxHeight: 400)),
        );
        final bar = tester.renderObject<RenderBox>(find.byKey(barKey));
        final positions = keys
            .map((key) => tester.getTopLeft(find.byKey(key)))
            .toList();
        final initial = Size(aligned ? 200 : 164, 64);
        expect(bar.size, initial);
        expect(bar.getDryLayout(exact), const Size(164, 64));
        expect(bar.getDryLayout(narrow), const Size(163.75, 150));
        expect(bar.size, initial);
        expect(
          keys.map((key) => tester.getTopLeft(find.byKey(key))),
          positions,
        );
        await tester.pumpWidget(frame(narrow));
        expect(bar.size, const Size(163.75, 150));
      }

      await tester.pumpWidget(
        const Center(child: OverflowBar(textDirection: TextDirection.ltr)),
      );
      final empty = tester.renderObject<RenderBox>(find.byType(OverflowBar));
      expect(
        empty.getDryLayout(
          const BoxConstraints(
            minWidth: 5,
            maxWidth: 200,
            minHeight: 8,
            maxHeight: 120,
          ),
        ),
        const Size(5, 8),
      );
    },
  );
}
