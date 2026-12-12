import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const expected = <String, int>{'top': 1, 'above': 0, 'below': 0};
  for (final MapEntry<String, int> testcase in expected.entries) {
    testWidgets('Rearrange ${testcase.key} keeps the original children and updates the top hit', (
      WidgetTester tester,
    ) async {
      final taps = <int>[];
      final overlayKey = GlobalKey<OverlayState>();
      OverlayEntry entry(int index) {
        return OverlayEntry(
          builder: (BuildContext context) => Positioned(
            left: 0,
            top: 0,
            width: 40,
            height: 40,
            child: GestureDetector(
              key: ValueKey<int>(index),
              behavior: HitTestBehavior.opaque,
              onTap: () => taps.add(index),
            ),
          ),
        );
      }

      final initial = List<OverlayEntry>.generate(4, entry);
      final added = entry(4);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Overlay(key: overlayKey, initialEntries: initial),
        ),
      );
      final before = <Element>[
        for (var i = 0; i < 4; i++) tester.element(find.byKey(ValueKey<int>(i))),
      ];
      overlayKey.currentState!.rearrange(
        <OverlayEntry>[initial[3], added, initial[2], initial[0]],
        above: testcase.key == 'above' ? initial[2] : null,
        below: testcase.key == 'below' ? initial[2] : null,
      );
      addTearDown(() {
        for (final item in <OverlayEntry>[...initial, added]) {
          item.remove();
          item.dispose();
        }
      });
      await tester.pump();
      for (var i = 0; i < 4; i++) {
        expect(tester.element(find.byKey(ValueKey<int>(i))), same(before[i]));
      }
      await tester.tapAt(const Offset(5, 5));
      expect(taps, <int>[testcase.value]);
    });
  }
}
