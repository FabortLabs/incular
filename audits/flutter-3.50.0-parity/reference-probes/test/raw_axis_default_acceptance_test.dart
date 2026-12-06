import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Widget rawPan({
  required List<Offset> starts,
  required List<Offset> deltas,
  DragStartBehavior startBehavior = DragStartBehavior.start,
  bool onlyAcceptOnThreshold = false,
  bool competeWithTap = false,
}) {
  final detector = RawGestureDetector(
    behavior: HitTestBehavior.opaque,
    gestures: <Type, GestureRecognizerFactory>{
      PanGestureRecognizer:
          GestureRecognizerFactoryWithHandlers<PanGestureRecognizer>(
            PanGestureRecognizer.new,
            (pan) {
              pan.onlyAcceptDragOnThreshold = onlyAcceptOnThreshold;
              pan.dragStartBehavior = startBehavior;
              pan.onStart = (details) => starts.add(details.globalPosition);
              pan.onUpdate = (details) => deltas.add(details.delta);
            },
          ),
    },
    child: const SizedBox.expand(),
  );
  return Directionality(
    textDirection: TextDirection.ltr,
    child: competeWithTap
        ? GestureDetector(onTap: () {}, child: detector)
        : detector,
  );
}

void main() {
  testWidgets('an uncontested raw pan accepts before tiny movement', (
    tester,
  ) async {
    final starts = <Offset>[];
    final deltas = <Offset>[];
    await tester.pumpWidget(rawPan(starts: starts, deltas: deltas));
    final drag = await tester.startGesture(const Offset(100, 100));
    addTearDown(drag.removePointer);
    await tester.pump();
    expect(starts, [const Offset(100, 100)]);
    expect(deltas, isEmpty);
    await drag.moveBy(const Offset(1, 2));
    expect(deltas, [const Offset(1, 2)]);
    await drag.up();
  });

  for (final behavior in DragStartBehavior.values) {
    testWidgets('a tap leaving the arena releases a raw pan with $behavior', (
      tester,
    ) async {
      final starts = <Offset>[];
      final deltas = <Offset>[];
      await tester.pumpWidget(
        rawPan(
          starts: starts,
          deltas: deltas,
          startBehavior: behavior,
          competeWithTap: true,
        ),
      );
      final drag = await tester.startGesture(const Offset(100, 100));
      addTearDown(drag.removePointer);
      await tester.pump();
      expect(starts, isEmpty);
      await drag.moveBy(const Offset(25, 0));
      await tester.pump();
      if (behavior == DragStartBehavior.start) {
        expect(starts, [const Offset(125, 100)]);
        expect(deltas, isEmpty);
      } else {
        expect(starts, [const Offset(100, 100)]);
        expect(deltas, [const Offset(25, 0)]);
      }
      await drag.moveBy(const Offset(1, 2));
      expect(deltas.last, const Offset(1, 2));
      await drag.up();
    });
  }

  testWidgets('the threshold option delays callbacks for an uncontested pan', (
    tester,
  ) async {
    final starts = <Offset>[];
    final deltas = <Offset>[];
    await tester.pumpWidget(
      rawPan(starts: starts, deltas: deltas, onlyAcceptOnThreshold: true),
    );
    final drag = await tester.startGesture(const Offset(100, 100));
    addTearDown(drag.removePointer);
    await tester.pump();
    await drag.moveBy(const Offset(1, 2));
    expect(starts, isEmpty);
    expect(deltas, isEmpty);
    await drag.moveBy(const Offset(40, 0));
    expect(starts, [const Offset(141, 102)]);
    expect(deltas, isEmpty);
    await drag.moveBy(const Offset(1, 2));
    expect(deltas, [const Offset(1, 2)]);
    await drag.up();
  });
}
