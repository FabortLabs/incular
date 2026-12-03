import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'the same raw tap detector keeps mouse button handlers separate',
    (tester) async {
      final calls = <String>[];
      final handle = tester.ensureSemantics();
      await tester.pumpWidget(
        Center(
          child: RawGestureDetector(
            behavior: HitTestBehavior.opaque,
            gestures: {
              TapGestureRecognizer:
                  GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(
                    TapGestureRecognizer.new,
                    (tap) {
                      tap.onTapDown = (_) => calls.add('primaryDown');
                      tap.onTapUp = (_) => calls.add('primaryUp');
                      tap.onTapCancel = () => calls.add('primaryCancel');
                      tap.onSecondaryTapDown = (_) =>
                          calls.add('secondaryDown');
                      tap.onSecondaryTapUp = (_) => calls.add('secondaryUp');
                      tap.onSecondaryTapCancel = () =>
                          calls.add('secondaryCancel');
                      tap.onTertiaryTapDown = (_) => calls.add('tertiaryDown');
                      tap.onTertiaryTapUp = (_) => calls.add('tertiaryUp');
                      tap.onTertiaryTapCancel = () =>
                          calls.add('tertiaryCancel');
                    },
                  ),
            },
            child: const SizedBox.square(dimension: 100),
          ),
        ),
      );
      final at = tester.getCenter(find.byType(RawGestureDetector));
      for (final (button, name) in [
        (kSecondaryMouseButton, 'secondary'),
        (kPrimaryMouseButton, 'primary'),
        (kTertiaryButton, 'tertiary'),
        (kPrimaryMouseButton, 'primary'),
      ]) {
        final g = await tester.startGesture(
          at,
          kind: PointerDeviceKind.mouse,
          buttons: button,
        );
        await tester.pump();
        expect(calls, ['${name}Down']);
        await g.up();
        expect(calls, ['${name}Down', '${name}Up']);
        calls.clear();
        final cancelled = await tester.startGesture(
          at,
          kind: PointerDeviceKind.mouse,
          buttons: button,
        );
        await tester.pump();
        await cancelled.cancel();
        expect(calls, ['${name}Down', '${name}Cancel']);
        calls.clear();
      }
      final chord = await tester.startGesture(
        at,
        kind: PointerDeviceKind.mouse,
        buttons: kPrimaryMouseButton | kSecondaryMouseButton,
      );
      await tester.pump(const Duration(milliseconds: 110));
      await chord.up();
      expect(calls, isEmpty);

      final finder = find.byType(RawGestureDetector);
      final secondary = await tester.startGesture(
        at,
        kind: PointerDeviceKind.mouse,
        buttons: kSecondaryMouseButton,
      );
      await secondary.up();
      expect(calls, ['secondaryDown', 'secondaryUp']);
      calls.clear();
      final owner = tester.binding.pipelineOwner.semanticsOwner!;
      owner.performAction(
        tester.semantics.find(finder).id,
        SemanticsAction.tap,
      );
      expect(calls, ['primaryDown', 'primaryUp']);
      handle.dispose();
    },
  );
}
