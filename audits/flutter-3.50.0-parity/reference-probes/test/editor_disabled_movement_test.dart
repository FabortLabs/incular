import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('navigation without interactive selection always leaves a caret', (tester) async {
    const text = 'aa aa aa\naa aa aa\naa aa aa';
    final controller = TextEditingController(text: text);
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      TestWidgetsApp(
        home: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 201,
            height: 200,
            child: EditableText(
              controller: controller,
              focusNode: focus,
              autofocus: true,
              maxLines: null,
              cursorWidth: 0,
              style: const TextStyle(fontSize: 10),
              cursorColor: const Color(0xff2196f3),
              backgroundCursorColor: const Color(0xff9e9e9e),
              enableInteractiveSelection: false,
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    final apple = defaultTargetPlatform == TargetPlatform.macOS;
    const shift = LogicalKeyboardKey.shiftLeft;
    const control = LogicalKeyboardKey.controlLeft;
    const alt = LogicalKeyboardKey.altLeft;
    const command = LogicalKeyboardKey.metaLeft;
    const left = LogicalKeyboardKey.arrowLeft;
    const right = LogicalKeyboardKey.arrowRight;
    const up = LogicalKeyboardKey.arrowUp;
    const down = LogicalKeyboardKey.arrowDown;
    const pageDown = LogicalKeyboardKey.pageDown;
    final steps = <(LogicalKeyboardKey, List<LogicalKeyboardKey>)>[
      (left, [shift, apple ? alt : control]),
      (right, [shift, apple ? alt : control]),
      (left, [shift, apple ? command : alt]),
      (right, [shift, apple ? command : alt]),
      (down, [shift]),
      (up, [shift]),
      (down, [shift, apple ? alt : control]),
      (down, [shift, apple ? command : alt]),
      (pageDown, [shift]),
    ];
    const offsets = [12, 14, 9, 17, 22, 4, 18, 26, 22];
    for (var i = 0; i < steps.length; i++) {
      final (key, modifiers) = steps[i];
      controller.selection = const TextSelection.collapsed(offset: 13);
      await tester.pump();
      for (final modifier in modifiers) {
        await tester.sendKeyDownEvent(modifier);
      }
      await tester.sendKeyEvent(key);
      for (final modifier in modifiers.reversed) {
        await tester.sendKeyUpEvent(modifier);
      }
      await tester.pump();
      expect(controller.text, text);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(
        controller.selection,
        TextSelection.collapsed(
          offset: offsets[i],
          affinity: i == 3 || (i == 7 && apple) ? TextAffinity.upstream : TextAffinity.downstream,
        ),
        reason: '$i $key on $defaultTargetPlatform',
      );
    }
  }, variant: TargetPlatformVariant.desktop());
}
