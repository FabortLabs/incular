import 'dart:ui' show SemanticsFlag;

import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'mobile password echo uses the old UTF-16 caret, not the end of the value',
    (WidgetTester tester) async {
      final key = GlobalKey<EditableTextState>();
      final controller = TextEditingController();
      final focus = FocusNode();
      final semantics = tester.ensureSemantics();
      tester.platformDispatcher.brieflyShowPasswordTestValue = true;
      final deterministic = EditableText.debugDeterministicCursor;
      EditableText.debugDeterministicCursor = false;
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      addTearDown(tester.platformDispatcher.resetBrieflyShowPassword);
      addTearDown(() {
        EditableText.debugDeterministicCursor = deterministic;
      });

      await tester.pumpWidget(
        TestWidgetsApp(
          home: EditableText(
            key: key,
            controller: controller,
            focusNode: focus,
            obscureText: true,
            style: const TextStyle(fontSize: 14),
            cursorColor: const Color(0xff000000),
            backgroundCursorColor: const Color(0xff555555),
          ),
        ),
      );
      final editable = find.byType(EditableText);
      await tester.showKeyboard(editable);
      expect(focus.hasPrimaryFocus, isTrue);

      String visible() =>
          (key.currentState!.renderEditable.text! as TextSpan).text!;
      Future<void> hostValue(String text, int offset) async {
        tester.testTextInput.updateEditingValue(
          TextEditingValue(
            text: text,
            selection: TextSelection.collapsed(offset: offset),
          ),
        );
        await tester.pump();
      }

      await hostValue('A😀B', 3);
      expect(visible(), '••••');
      await hostValue('A😀WB', 4);
      expect(visible(), '•••W•');
      expect(controller.selection, const TextSelection.collapsed(offset: 4));
      SemanticsNode root = tester.getSemantics(editable);
      while (root.parent != null) {
        root = root.parent!;
      }
      final obscuredValues = <String>[];
      void collect(SemanticsNode node) {
        final data = node.getSemanticsData();
        if (data.hasFlag(SemanticsFlag.isObscured)) {
          obscuredValues.add(data.value);
        }
        node.visitChildren((SemanticsNode child) {
          collect(child);
          return true;
        });
      }

      collect(root);
      expect(obscuredValues, <String>['•••••']);
      for (int tick = 0; tick < 3; tick++) {
        await tester.pump(const Duration(milliseconds: 500));
      }
      expect(visible(), '•••••');

      await hostValue('AB', 1);
      await hostValue('A😀B', 3);
      expect(visible(), '••••');
      semantics.dispose();
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{
      TargetPlatform.android,
    }),
  );
}
