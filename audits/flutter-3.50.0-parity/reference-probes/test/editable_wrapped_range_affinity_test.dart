import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const text =
    'Now is the time for all good people to come to the aid of their country. '
    'Now is the time for all good people to come to the aid of their country.';

void main() {
  testWidgets(
    'line shortcuts use the affinity of the selection extent, not the stored range flag',
    (tester) async {
      final controller = TextEditingController(text: text);
      final focus = FocusNode();
      final causes = <SelectionChangedCause?>[];
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);

      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: DefaultTextEditingShortcuts(
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 400,
                child: EditableText(
                  controller: controller,
                  focusNode: focus,
                  autofocus: true,
                  maxLines: 10,
                  onSelectionChanged: (_, cause) => causes.add(cause),
                  textAlign: TextAlign.right,
                  style: const TextStyle(fontSize: 14),
                  cursorColor: const Color(0xff000000),
                  backgroundCursorColor: const Color(0xffffffff),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      final windows = defaultTargetPlatform == TargetPlatform.windows;

      Future<void> shift(LogicalKeyboardKey key) async {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(key);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        await tester.pump();
      }

      controller.selection = const TextSelection(
        baseOffset: 32,
        extentOffset: 58,
        affinity: TextAffinity.downstream,
      );
      await tester.pump();
      expect(controller.selection.extent.affinity, TextAffinity.upstream);
      causes.clear();
      await shift(LogicalKeyboardKey.end);
      expect(controller.selection.baseOffset, 32);
      expect(controller.selection.extentOffset, windows ? 84 : 58);
      expect(causes, windows ? [SelectionChangedCause.keyboard] : isEmpty);

      controller.selection = const TextSelection(
        baseOffset: 32,
        extentOffset: 29,
        affinity: TextAffinity.upstream,
      );
      await tester.pump();
      expect(controller.selection.extent.affinity, TextAffinity.downstream);
      causes.clear();
      await shift(LogicalKeyboardKey.home);
      expect(controller.selection.baseOffset, 32);
      expect(controller.selection.extentOffset, windows ? 0 : 29);
      expect(causes, windows ? [SelectionChangedCause.keyboard] : isEmpty);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.linux,
      TargetPlatform.windows,
    }),
  );
}
