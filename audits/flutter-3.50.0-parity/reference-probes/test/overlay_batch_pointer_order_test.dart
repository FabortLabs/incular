import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const expected = <String, String>{'top': 'new 2', 'below': 'base', 'above': 'top'};
  for (final MapEntry<String, String> testcase in expected.entries) {
    testWidgets('Batch insertion ${testcase.key} preserves the base and routes the top hit', (
      WidgetTester tester,
    ) async {
      final taps = <String>[];
      final overlayKey = GlobalKey<OverlayState>();
      final attached = <OverlayEntry>[];
      OverlayEntry entry(String label) {
        return OverlayEntry(
          builder: (BuildContext context) => Positioned(
            left: 0,
            top: 0,
            width: 40,
            height: 40,
            child: GestureDetector(
              key: ValueKey<String>(label),
              behavior: HitTestBehavior.opaque,
              onTap: () => taps.add(label),
            ),
          ),
        );
      }

      final base = entry('base');
      attached.add(base);
      if (testcase.key == 'above') {
        attached.add(entry('top'));
      }
      addTearDown(() {
        for (final item in attached) {
          item.remove();
          item.dispose();
        }
      });
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Overlay(key: overlayKey, initialEntries: attached),
        ),
      );
      final baseFinder = find.byKey(const ValueKey<String>('base'));
      final Element initialBase = tester.element(baseFinder);
      final incoming = <OverlayEntry>[entry('new 1'), entry('new 2')];
      overlayKey.currentState!.insertAll(
        incoming,
        above: testcase.key == 'above' ? base : null,
        below: testcase.key == 'below' ? base : null,
      );
      attached.addAll(incoming);
      await tester.pump();
      expect(tester.element(baseFinder), same(initialBase));
      await tester.tapAt(const Offset(5, 5));
      expect(taps, <String>[testcase.value]);
    });
  }
}
