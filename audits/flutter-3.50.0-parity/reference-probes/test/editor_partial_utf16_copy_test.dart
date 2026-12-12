import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Flutter decodes an exact escaped clipboard selection', () {
    const wire = r'{"method":"Clipboard.setData","args":{"text":"\ude00\u0062"}}';
    final bytes = Uint8List.fromList(utf8.encode(wire));
    final call = SystemChannels.platform.codec.decodeMethodCall(ByteData.sublistView(bytes));
    expect(call.method, 'Clipboard.setData');
    expect((call.arguments['text'] as String).codeUnits, [0xde00, 0x62]);
  });

  testWidgets('Copy uses exact UTF-16 selection even inside a surrogate pair', (tester) async {
    const text = 'a😀b';
    final controller = TextEditingController(text: text);
    final focus = FocusNode();
    final copied = <List<int>>[];
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        final payload = call.arguments as Map<dynamic, dynamic>;
        copied.add((payload['text'] as String).codeUnits);
      }
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);

    await tester.pumpWidget(
      TestWidgetsApp(
        home: Align(
          alignment: Alignment.topLeft,
          child: EditableText(
            controller: controller,
            focusNode: focus,
            style: const TextStyle(fontSize: 12),
            cursorColor: const Color(0xff000000),
            backgroundCursorColor: const Color(0xff666666),
          ),
        ),
      ),
    );
    await tester.showKeyboard(find.byType(EditableText));
    const controls = [
      (2, 4, [0xde00, 0x62]),
      (4, 2, [0xde00, 0x62]),
      (0, 2, [0x61, 0xd83d]),
      (2, 0, [0x61, 0xd83d]),
      (1, 3, [0xd83d, 0xde00]),
      (3, 1, [0xd83d, 0xde00]),
      (0, 1, [0x61]),
    ];
    for (final (base, extent, units) in controls) {
      final selection = TextSelection(baseOffset: base, extentOffset: extent);
      tester.testTextInput.updateEditingValue(TextEditingValue(text: text, selection: selection));
      await tester.pump();
      expect(controller.selection, selection);
      for (final shortcut in [true, false]) {
        copied.clear();
        if (shortcut) {
          await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
          await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
          await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
        } else {
          tester
              .state<EditableTextState>(find.byType(EditableText))
              .copySelection(SelectionChangedCause.toolbar);
        }
        await tester.pump();
        expect(copied, [units], reason: 'UTF-16 selection $base→$extent, key: $shortcut');
        expect(controller.text, text);
        expect(controller.selection, selection);
        expect(focus.hasPrimaryFocus, isTrue);
      }
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));
}
