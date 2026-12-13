import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Widget detector(List<String> events, {required bool competing}) {
  return Directionality(
    textDirection: TextDirection.ltr,
    child: Center(
      child: RawGestureDetector(
        behavior: HitTestBehavior.opaque,
        gestures: {
          TapGestureRecognizer:
              GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(
                TapGestureRecognizer.new,
                (tap) {
                  tap.onTapDown = (_) => events.add('down');
                  tap.onTapCancel = () => events.add('cancel');
                  tap.onTap = () => events.add('tap');
                },
              ),
          if (competing)
            LongPressGestureRecognizer:
                GestureRecognizerFactoryWithHandlers<
                  LongPressGestureRecognizer
                >(LongPressGestureRecognizer.new, (hold) {
                  hold.onLongPressStart = (_) => events.add('hold');
                  hold.onLongPressEnd = (_) => events.add('end');
                }),
        },
        child: const SizedBox.square(dimension: 100),
      ),
    ),
  );
}

void main() {
  testWidgets(
    'a contested raw tap reports down at 100ms and cancels when the hold wins',
    (tester) async {
      final events = <String>[];
      await tester.pumpWidget(detector(events, competing: true));
      final pointer = await tester.startGesture(
        tester.getCenter(find.byType(RawGestureDetector)),
      );
      await tester.pump(const Duration(milliseconds: 99));
      expect(events, isEmpty);
      await tester.pump(const Duration(milliseconds: 1));
      expect(events, ['down']);
      await tester.pump(const Duration(milliseconds: 399));
      expect(events, ['down']);
      await tester.pump(const Duration(milliseconds: 1));
      expect(events, ['down', 'cancel', 'hold']);
      await pointer.up();
      expect(events, ['down', 'cancel', 'hold', 'end']);
    },
  );

  testWidgets(
    'an uncontested raw tap reports down on acceptance before its deadline',
    (tester) async {
      final events = <String>[];
      await tester.pumpWidget(detector(events, competing: false));
      final pointer = await tester.startGesture(
        tester.getCenter(find.byType(RawGestureDetector)),
      );
      await tester.pump();
      expect(events, ['down']);
      await pointer.up();
      expect(events, ['down', 'tap']);
    },
  );

  testWidgets('a fresh touch taps after the previous touch lost to a hold', (
    tester,
  ) async {
    final events = <String>[];
    await tester.pumpWidget(detector(events, competing: true));
    final at = tester.getCenter(find.byType(RawGestureDetector));
    final first = await tester.startGesture(at, pointer: 7);
    await tester.pump(const Duration(milliseconds: 500));
    expect(events, ['down', 'cancel', 'hold']);
    await first.up();
    expect(events, ['down', 'cancel', 'hold', 'end']);
    events.clear();

    final second = await tester.startGesture(at, pointer: 8);
    await second.up();
    expect(events, ['down', 'tap']);
  });
}
