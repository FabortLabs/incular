import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final transformHitTests in [true, false]) {
    testWidgets(
      'Raw pan keeps the down-time coordinate map (transformHitTests: $transformHitTests)',
      (tester) async {
        final scale = ValueNotifier(2.0);
        addTearDown(scale.dispose);
        final starts = <DragStartDetails>[];
        final moves = <DragUpdateDetails>[];
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Stack(
              children: [
                Positioned(
                  left: 50,
                  top: 50,
                  child: ValueListenableBuilder<double>(
                    valueListenable: scale,
                    builder: (context, value, child) => Transform.scale(
                      scale: value,
                      alignment: Alignment.topLeft,
                      transformHitTests: transformHitTests,
                      child: child,
                    ),
                    child: RawGestureDetector(
                      behavior: HitTestBehavior.opaque,
                      gestures: <Type, GestureRecognizerFactory>{
                        PanGestureRecognizer:
                            GestureRecognizerFactoryWithHandlers<
                              PanGestureRecognizer
                            >(PanGestureRecognizer.new, (recognizer) {
                              recognizer.onStart = starts.add;
                              recognizer.onUpdate = moves.add;
                            }),
                      },
                      child: const SizedBox.square(dimension: 100),
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
        final drag = await tester.startGesture(const Offset(90, 100));
        addTearDown(drag.removePointer);
        await tester.pump();
        expect(starts.single.globalPosition, const Offset(90, 100));
        expect(
          starts.single.localPosition,
          transformHitTests ? const Offset(20, 25) : const Offset(40, 50),
        );
        scale.value = 3;
        await tester.pump();
        await drag.moveBy(const Offset(8, 6));
        expect(moves.single.globalPosition, const Offset(98, 106));
        expect(
          moves.single.localPosition,
          transformHitTests ? const Offset(24, 28) : const Offset(48, 56),
        );
        expect(
          moves.single.delta,
          transformHitTests ? const Offset(4, 3) : const Offset(8, 6),
        );
        await drag.up();
      },
    );
  }
}
