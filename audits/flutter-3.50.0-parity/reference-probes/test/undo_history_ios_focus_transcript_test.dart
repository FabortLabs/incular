import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'iOS publishes on owner switches and value commits but not client removal',
    (tester) async {
      final a = ValueNotifier<int>(0);
      final b = ValueNotifier<int>(100);
      final focusA = FocusNode();
      final focusB = FocusNode();
      final focusOutside = FocusNode();
      final log = <(bool, bool)>[];
      final messenger = tester.binding.defaultBinaryMessenger;
      addTearDown(a.dispose);
      addTearDown(b.dispose);
      addTearDown(focusA.dispose);
      addTearDown(focusB.dispose);
      addTearDown(focusOutside.dispose);
      addTearDown(
        () => messenger.setMockMethodCallHandler(
          SystemChannels.undoManager,
          null,
        ),
      );
      messenger.setMockMethodCallHandler(SystemChannels.undoManager, (
        call,
      ) async {
        expectSync(call.method, 'UndoManager.setUndoState');
        final args = call.arguments as Map<Object?, Object?>;
        log.add((args['canUndo']! as bool, args['canRedo']! as bool));
      });

      Widget history(FocusNode node, ValueNotifier<int> value) =>
          UndoHistory<int>(
            focusNode: node,
            value: value,
            onTriggered: (next) => value.value = next,
            child: Focus(
              focusNode: node,
              child: const SizedBox.square(dimension: 20),
            ),
          );
      Widget scene({required bool includeSecond}) => Directionality(
        textDirection: TextDirection.ltr,
        child: Row(
          children: [
            history(focusA, a),
            if (includeSecond) history(focusB, b),
            Focus(
              focusNode: focusOutside,
              child: const SizedBox.square(dimension: 20),
            ),
          ],
        ),
      );

      const throttle = Duration(milliseconds: 500);
      await tester.pumpWidget(scene(includeSecond: true));
      await tester.pump(throttle);
      a.value = 1;
      b.value = 101;
      await tester.pump(throttle);
      expect(log, isEmpty);

      focusA.requestFocus();
      await tester.pump();
      expect(log, [(true, false)]);
      log.clear();
      focusB.requestFocus();
      await tester.pump();
      expect(log, [(true, false)]);
      log.clear();

      b.value = 102;
      await tester.pump(const Duration(milliseconds: 499));
      expect(log, isEmpty);
      await tester.pump(const Duration(milliseconds: 1));
      expect(log, [(true, false)]);
      log.clear();

      focusOutside.requestFocus();
      await tester.pump();
      expect(UndoManager.client, isNull);
      await tester.pumpWidget(scene(includeSecond: false));
      expect(UndoManager.client, isNull);
      expect(log, isEmpty);

      focusA.requestFocus();
      await tester.pump();
      expect(UndoManager.client, isNotNull);
      expect(log, [(true, false)]);
      log.clear();
      await tester.pumpWidget(const SizedBox.shrink());
      expect(UndoManager.client, isNull);
      expect(log, isEmpty);
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{TargetPlatform.iOS}),
  );
}
