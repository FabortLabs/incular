import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Widget detector(List<String> calls, {required bool tap, required bool drag}) {
  return Directionality(
    textDirection: TextDirection.ltr,
    child: Center(
      child: RawGestureDetector(
        behavior: HitTestBehavior.opaque,
        gestures: {
          if (tap)
            TapGestureRecognizer:
                GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(
                  TapGestureRecognizer.new,
                  (recognizer) => recognizer.onTap = () => calls.add('tap'),
                ),
          if (drag)
            HorizontalDragGestureRecognizer:
                GestureRecognizerFactoryWithHandlers<
                  HorizontalDragGestureRecognizer
                >(HorizontalDragGestureRecognizer.new, (recognizer) {
                  recognizer.onStart = (_) => calls.add('start');
                  recognizer.onUpdate = (_) => calls.add('update');
                  recognizer.onEnd = (_) => calls.add('end');
                }),
        },
        child: const SizedBox(width: 120, height: 80),
      ),
    ),
  );
}

void main() {
  testWidgets('removing a competing drag keeps the pending tap', (
    tester,
  ) async {
    final calls = <String>[];
    await tester.pumpWidget(detector(calls, tap: true, drag: true));
    final finder = find.byType(RawGestureDetector);
    final retained = tester.element(finder);
    final gesture = await tester.startGesture(tester.getCenter(finder));
    await tester.pumpWidget(detector(calls, tap: true, drag: false));
    expect(tester.element(finder), same(retained));
    expect(calls, isEmpty);
    await gesture.up();
    expect(calls, ['tap']);
  });

  testWidgets('removing a losing tap keeps the active drag', (tester) async {
    final calls = <String>[];
    await tester.pumpWidget(detector(calls, tap: true, drag: true));
    final finder = find.byType(RawGestureDetector);
    final retained = tester.element(finder);
    final gesture = await tester.startGesture(tester.getCenter(finder));
    await gesture.moveBy(const Offset(25, 0));
    expect(calls.first, 'start');
    calls.clear();
    await tester.pumpWidget(detector(calls, tap: false, drag: true));
    expect(tester.element(finder), same(retained));
    expect(calls, isEmpty);
    await gesture.moveBy(const Offset(12, 0));
    await gesture.up();
    expect(calls, ['update', 'end']);
  });

  testWidgets('removing a winning drag does not revive the lost tap', (
    tester,
  ) async {
    final calls = <String>[];
    await tester.pumpWidget(detector(calls, tap: true, drag: true));
    final finder = find.byType(RawGestureDetector);
    final gesture = await tester.startGesture(tester.getCenter(finder));
    await gesture.moveBy(const Offset(25, 0));
    expect(calls.first, 'start');
    calls.clear();
    await tester.pumpWidget(detector(calls, tap: true, drag: false));
    await gesture.moveBy(const Offset(12, 0));
    await gesture.up();
    expect(calls, isEmpty);
  });
}
