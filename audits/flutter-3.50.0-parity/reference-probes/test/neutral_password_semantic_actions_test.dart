import 'dart:ui' as ui;

import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('neutral password editor reports the exact focused action mask', (
    tester,
  ) async {
    const secret = 'super-secret-password!!1';
    final controller = TextEditingController(text: secret);
    final focus = FocusNode();
    final semantics = tester.ensureSemantics();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    Widget scene(bool mask) => TestWidgetsApp(
      home: EditableText(
        controller: controller,
        focusNode: focus,
        obscureText: mask,
        style: const TextStyle(fontSize: 14),
        cursorColor: const Color(0xff000000),
        backgroundCursorColor: const Color(0xffaaaaaa),
      ),
    );
    final masked = '•' * 24;
    SemanticsData editor(String value) =>
        find.semantics.byValue(value).evaluate().single.getSemanticsData();

    await tester.pumpWidget(scene(true));
    expect(editor(masked).value, masked);
    expect(editor(masked).actions, 0);
    expect(editor(masked).hasFlag(ui.SemanticsFlag.isObscured), true);
    expect(editor(masked).hasFlag(ui.SemanticsFlag.isFocusable), true);

    await tester.pumpWidget(scene(false));
    expect(editor(secret).value, secret);
    expect(editor(secret).actions, 0);
    focus.requestFocus();
    await tester.pumpWidget(scene(true));
    final data = editor(masked);
    expect(data.value, '•' * 24);
    expect(data.hasFlag(ui.SemanticsFlag.isFocused), true);
    expect(data.hasFlag(ui.SemanticsFlag.isObscured), true);
    expect(data.textSelection, const TextSelection.collapsed(offset: 24));
    expect(
      data.actions,
      <ui.SemanticsAction>[
        ui.SemanticsAction.moveCursorBackwardByCharacter,
        ui.SemanticsAction.moveCursorBackwardByWord,
        ui.SemanticsAction.setSelection,
        ui.SemanticsAction.setText,
      ].fold<int>(0, (bits, action) => bits | action.index),
    );
    semantics.dispose();
  });
}
