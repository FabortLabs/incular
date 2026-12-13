import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final explicit in [false, true]) {
    testWidgets(
      'size transition placement in RTL with explicit alignment=$explicit',
      (tester) async {
        final drive = AnimationController(vsync: const TestVSync());
        addTearDown(drive.dispose);
        const transition = Key('transition');
        const leaf = Key('leaf');
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.rtl,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizeTransition(
                key: transition,
                sizeFactor: drive,
                fixedCrossAxisSizeFactor: 2,
                alignment: explicit ? Alignment.topLeft : null,
                child: const SizedBox.square(key: leaf, dimension: 100),
              ),
            ),
          ),
        );
        for (final sample in [0.0, 0.5, 1.0]) {
          drive.value = sample;
          await tester.pump();
          expect(
            tester.getSize(find.byKey(transition)),
            Size(200, 100 * sample),
          );
          expect(
            tester.getRect(find.byKey(leaf, skipOffstage: false)),
            Rect.fromLTWH(
              explicit ? 0 : 100,
              explicit ? 0 : 50 * (sample - 1),
              100,
              100,
            ),
          );
        }
      },
    );
  }
}
