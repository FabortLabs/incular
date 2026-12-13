import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const text =
    'Now is the time for all good people to come to the aid of their country. '
    'Now is the time for all good people to come to the aid of their country.';

void main() {
  testWidgets('vertical arrow starts on the visual side of a soft wrap', (
    tester,
  ) async {
    final controller = TextEditingController(text: text);
    final focus = FocusNode();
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
    for (final (affinity, key, expected) in [
      (TextAffinity.upstream, LogicalKeyboardKey.arrowUp, 28),
      (TextAffinity.upstream, LogicalKeyboardKey.arrowDown, 83),
      (TextAffinity.downstream, LogicalKeyboardKey.arrowUp, 32),
      (TextAffinity.downstream, LogicalKeyboardKey.arrowDown, 86),
    ]) {
      controller.selection = TextSelection.collapsed(
        offset: 58,
        affinity: affinity,
      );
      await tester.pump();
      await tester.sendKeyEvent(key);
      await tester.pump();
      expect(controller.selection, TextSelection.collapsed(offset: expected));
    }
  }, variant: const TargetPlatformVariant({TargetPlatform.linux}));
}
