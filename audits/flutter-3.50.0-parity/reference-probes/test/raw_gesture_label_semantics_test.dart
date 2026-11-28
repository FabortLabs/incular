import 'package:flutter/gestures.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final focusable in [false, true]) {
    testWidgets('raw gesture labels keep tap with focusable=$focusable', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      final focus = FocusNode();
      addTearDown(focus.dispose);
      const labelKey = ValueKey('Raw control label');
      var taps = 0;
      Widget build({required bool excluded}) {
        Widget child = RawGestureDetector(
          excludeFromSemantics: excluded,
          gestures: <Type, GestureRecognizerFactory>{
            TapGestureRecognizer: GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(
              TapGestureRecognizer.new,
              (recognizer) => recognizer.onTap = () => taps++,
            ),
          },
          child: const Text('Raw control', key: labelKey),
        );
        if (focusable) {
          child = FocusableActionDetector(focusNode: focus, child: child);
        }
        return Directionality(
          textDirection: TextDirection.rtl,
          child: Center(child: child),
        );
      }

      await tester.pumpWidget(build(excluded: false));
      final label = find.byKey(labelKey);
      final node = tester.getSemantics(label);
      final data = node.getSemanticsData();
      expect(data.label, 'Raw control');
      expect(data.textDirection, TextDirection.rtl);
      expect(data.hasAction(SemanticsAction.tap), isTrue);
      expect(data.hasAction(SemanticsAction.focus), focusable);
      final owner = tester.binding.pipelineOwner.semanticsOwner!;
      owner.performAction(node.id, SemanticsAction.tap);
      expect(taps, 1);
      if (focusable) {
        owner.performAction(node.id, SemanticsAction.focus);
        await tester.pump();
        expect(focus.hasPrimaryFocus, isTrue);
      }

      await tester.pumpWidget(build(excluded: true));
      final excluded = tester.getSemantics(label).getSemanticsData();
      expect(excluded.label, 'Raw control');
      expect(excluded.hasAction(SemanticsAction.tap), isFalse);
      expect(excluded.hasAction(SemanticsAction.focus), focusable);
      await tester.tap(label);
      expect(taps, 2);
      handle.dispose();
    });
  }
}
