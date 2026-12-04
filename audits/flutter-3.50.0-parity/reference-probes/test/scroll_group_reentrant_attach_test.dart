import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final animate in [false, true]) {
    testWidgets('synchronous attachment while dispatching animate=$animate', (
      tester,
    ) async {
      final first = ScrollController();
      final second = ScrollController();
      final starts = <String>[];
      bool attachedDuringStart = false;
      Widget list(ScrollController controller) => ListView.builder(
        controller: controller,
        itemExtent: 50,
        itemCount: 20,
        itemBuilder: (context, index) => Text('Row $index'),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Row(
            children: [
              Expanded(
                child: NotificationListener<ScrollStartNotification>(
                  onNotification: (notification) {
                    starts.add('first');
                    if (!attachedDuringStart) {
                      attachedDuringStart = true;
                      first.attach(second.position);
                    }
                    return false;
                  },
                  child: list(first),
                ),
              ),
              Expanded(
                child: NotificationListener<ScrollStartNotification>(
                  onNotification: (notification) {
                    starts.add('second');
                    return false;
                  },
                  child: list(second),
                ),
              ),
            ],
          ),
        ),
      );
      final firstPosition = first.position;
      final secondPosition = second.position;
      expect(firstPosition.pixels, 0);
      expect(secondPosition.pixels, 0);
      if (animate) {
        final completion = first.animateTo(
          150,
          duration: const Duration(milliseconds: 100),
          curve: Curves.linear,
        );
        expect(starts, ['first', 'second']);
        expect(first.positions, hasLength(2));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(firstPosition.pixels, 75);
        expect(secondPosition.pixels, 75);
        await tester.pumpAndSettle();
        await completion;
        expect(firstPosition.pixels, 150);
        expect(secondPosition.pixels, 150);
      } else {
        first.jumpTo(150);
        expect(starts, ['first']);
        expect(first.positions, hasLength(2));
        expect(firstPosition.pixels, 150);
        expect(secondPosition.pixels, 0);
      }
      first.detach(secondPosition);
      await tester.pumpWidget(const SizedBox());
      first.dispose();
      second.dispose();
    });
  }
}
