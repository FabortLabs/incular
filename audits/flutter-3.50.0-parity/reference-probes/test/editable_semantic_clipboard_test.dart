// Authored: verify the editor's semantic clipboard callbacks without a design system.
import 'dart:ui' show SemanticsAction, SemanticsFlag;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _InvisibleControls extends EmptyTextSelectionControls
    with TextSelectionHandleControls {}

void main() {
  testWidgets(
    'semantic copy and cut do not require a visible toolbar',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final controller = TextEditingController(text: 'ABCDEFG');
      final focus = FocusNode();
      final controls = _InvisibleControls();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);

      String? clipboard;
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          clipboard =
              (call.arguments as Map<Object?, Object?>)['text'] as String?;
        } else if (call.method == 'Clipboard.getData') {
          return <String, Object?>{'text': clipboard};
        } else if (call.method == 'Clipboard.hasStrings') {
          return <String, Object>{'value': clipboard?.isNotEmpty ?? false};
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );

      Future<void> build({
        bool readOnly = false,
        bool obscure = false,
        bool selection = true,
      }) async {
        await tester.pumpWidget(
          MediaQuery(
            data: const MediaQueryData(),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: Overlay.wrap(
                child: EditableText(
                  controller: controller,
                  focusNode: focus,
                  style: const TextStyle(fontSize: 16),
                  cursorColor: const Color(0xFF000000),
                  backgroundCursorColor: const Color(0xFF888888),
                  selectAllOnFocus: false,
                  selectionControls: controls,
                  readOnly: readOnly,
                  obscureText: obscure,
                  enableInteractiveSelection: selection,
                ),
              ),
            ),
          ),
        );
      }

      final editable = find.byType(EditableText);
      final editorNode = find.semantics.byFlag(SemanticsFlag.isTextField);
      bool has(SemanticsAction action) =>
          editorNode.evaluate().single.getSemanticsData().hasAction(action);
      void perform(SemanticsAction action) {
        final node = editorNode.evaluate().single;
        tester.binding.pipelineOwner.semanticsOwner!.performAction(
          node.id,
          action,
        );
      }

      await build();
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 7,
      );
      await tester.pump();
      expect(has(SemanticsAction.copy), isFalse);
      expect(has(SemanticsAction.cut), isFalse);

      await tester.tapAt(tester.getTopLeft(editable) + const Offset(2, 2));
      await tester.pump();
      expect(focus.hasFocus, isTrue);
      controller.selection = const TextSelection.collapsed(offset: 7);
      await tester.pump();
      expect(has(SemanticsAction.copy), isFalse);
      expect(has(SemanticsAction.cut), isFalse);

      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 7,
      );
      await tester.pump();
      expect(find.text('Copy'), findsNothing);
      expect(has(SemanticsAction.copy), isTrue);
      expect(has(SemanticsAction.cut), isTrue);
      perform(SemanticsAction.copy);
      await tester.idle();
      expect(clipboard, 'ABCDEFG');
      expect(controller.text, 'ABCDEFG');

      expect(
        controller.selection,
        defaultTargetPlatform == TargetPlatform.android
            ? const TextSelection.collapsed(offset: 7)
            : const TextSelection(baseOffset: 0, extentOffset: 7),
      );
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 7,
      );

      await build(readOnly: true);
      expect(has(SemanticsAction.copy), isTrue);
      expect(has(SemanticsAction.cut), isFalse);

      await build(obscure: true);
      expect(has(SemanticsAction.copy), isFalse);
      expect(has(SemanticsAction.cut), isFalse);
      await build(selection: false);
      expect(has(SemanticsAction.copy), isFalse);
      expect(has(SemanticsAction.cut), isFalse);

      await build();
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      await tester.pump();
      expect(has(SemanticsAction.cut), isTrue);
      perform(SemanticsAction.cut);
      await tester.idle();
      expect(clipboard, 'ABC');
      expect(controller.text, 'DEFG');
      expect(controller.selection, const TextSelection.collapsed(offset: 0));
      semantics.dispose();
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{
      TargetPlatform.linux,
      TargetPlatform.android,
    }),
  );
}
