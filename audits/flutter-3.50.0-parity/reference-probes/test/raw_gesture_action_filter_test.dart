import 'package:flutter/gestures.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('filter a mounted detector without interrupting its touch', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    final key = GlobalKey<RawGestureDetectorState>();
    const label = ValueKey('label');
    var taps = 0;
    final dragDeltas = <double>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: RawGestureDetector(
            key: key,
            behavior: HitTestBehavior.opaque,
            gestures: <Type, GestureRecognizerFactory>{
              TapGestureRecognizer:
                  GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(
                    TapGestureRecognizer.new,
                    (recognizer) => recognizer.onTap = () => taps++,
                  ),
              HorizontalDragGestureRecognizer:
                  GestureRecognizerFactoryWithHandlers<
                    HorizontalDragGestureRecognizer
                  >(
                    HorizontalDragGestureRecognizer.new,
                    (recognizer) => recognizer.onUpdate = (details) {
                      dragDeltas.add(details.primaryDelta!);
                    },
                  ),
            },
            child: const SizedBox(
              width: 100,
              height: 80,
              child: Center(child: Text('Retained control', key: label)),
            ),
          ),
        ),
      ),
    );

    final finder = find.byKey(label);
    final initial = tester.getSemantics(finder);
    final owner = tester.binding.pipelineOwner.semanticsOwner!;
    bool has(SemanticsAction action) =>
        tester.getSemantics(finder).getSemanticsData().hasAction(action);
    expect(has(SemanticsAction.tap), isTrue);
    expect(has(SemanticsAction.scrollLeft), isTrue);
    expect(has(SemanticsAction.scrollRight), isTrue);
    final touch = await tester.startGesture(tester.getCenter(finder));
    key.currentState!.replaceSemanticsActions({SemanticsAction.scrollRight});
    await tester.pump();
    expect(tester.getSemantics(finder).id, initial.id);
    expect(has(SemanticsAction.tap), isFalse);
    expect(has(SemanticsAction.scrollLeft), isFalse);
    expect(has(SemanticsAction.scrollRight), isTrue);
    owner.performAction(initial.id, SemanticsAction.tap);
    owner.performAction(initial.id, SemanticsAction.scrollLeft);
    expect(taps, 0);
    expect(dragDeltas, isEmpty);
    owner.performAction(initial.id, SemanticsAction.scrollRight);
    expect(dragDeltas, [80]);
    await touch.up();
    expect(taps, 1);

    key.currentState!.replaceSemanticsActions({});
    await tester.pump();
    expect(
      tester.getSemantics(finder).getSemanticsData().label,
      'Retained control',
    );
    expect(has(SemanticsAction.scrollRight), isFalse);
    expect(tester.getSemantics(finder).id, isNot(initial.id));
    owner.performAction(initial.id, SemanticsAction.scrollRight);
    expect(dragDeltas, [80]);

    key.currentState!.replaceSemanticsActions({SemanticsAction.tap});
    await tester.pump();
    expect(has(SemanticsAction.tap), isTrue);
    expect(tester.getSemantics(finder).id, initial.id);
    owner.performAction(tester.getSemantics(finder).id, SemanticsAction.tap);
    expect(taps, 2);
    handle.dispose();
  });
}
