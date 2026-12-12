import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A fixed list prepends only when its cache windows overlap', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final mounted = <int>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListView(
          controller: controller,
          itemExtent: 200,
          children: List.generate(
            20,
            (index) => Builder(
              builder: (_) {
                mounted.add(index);
                return Text('$index');
              },
            ),
          ),
        ),
      ),
    );

    expect(mounted, [0, 1, 2, 3, 4]);
    for (final (offset, expected) in [
      (2025.0, [8, 9, 10, 11, 12, 13, 14]),
      (975.0, [7, 6, 5, 4, 3]),
      (3200.0, [14, 15, 16, 17, 18, 19]),
      (75.0, [0, 1, 2, 3, 4]),
    ]) {
      mounted.clear();
      controller.jumpTo(offset);
      expect(mounted, isEmpty);
      await tester.pump();
      expect(mounted, expected, reason: 'jump to $offset');
    }
  });
}
