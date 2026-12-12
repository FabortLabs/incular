// Authored: semantic Paste reads the clipboard only through the existing editor action.
import 'dart:ui' show SemanticsAction, SemanticsFlag;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _InvisibleControls extends EmptyTextSelectionControls
    with TextSelectionHandleControls {}

void main() {
  testWidgets(
    'semantic Paste follows status and focus without a visible toolbar',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final controller = TextEditingController(text: 'abcd');
      final focus = FocusNode();
      final controls = _InvisibleControls();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);

      var clipboard = 'XY';
      var reads = 0;
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.getData') {
          reads += 1;
          return <String, Object?>{'text': clipboard};
        }
        if (call.method == 'Clipboard.hasStrings') {
          return <String, Object>{'value': clipboard.isNotEmpty};
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );

      Future<void> build({bool readOnly = false, bool obscure = false}) async {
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
                ),
              ),
            ),
          ),
        );
      }

      final editorNode = find.semantics.byFlag(SemanticsFlag.isTextField);
      bool canPaste() => editorNode
          .evaluate()
          .single
          .getSemanticsData()
          .hasAction(SemanticsAction.paste);
      final editable = find.byType(EditableText);

      await build();
      await tester.pump();
      expect(canPaste(), isFalse);
      expect(reads, 0);
      await tester.tapAt(tester.getTopLeft(editable) + const Offset(2, 2));
      await tester.pump();
      controller.selection = const TextSelection(
        baseOffset: 1,
        extentOffset: 3,
      );
      await tester.pump();
      expect(canPaste(), isTrue);
      expect(reads, 0);
      expect(find.text('Paste'), findsNothing);

      final node = editorNode.evaluate().single;
      tester.binding.pipelineOwner.semanticsOwner!.performAction(
        node.id,
        SemanticsAction.paste,
      );
      await tester.idle();
      await tester.pump();
      expect(reads, 1);
      expect(controller.text, 'aXYd');
      expect(controller.selection, const TextSelection.collapsed(offset: 3));

      await build(readOnly: true);
      expect(canPaste(), isFalse);
      await build(obscure: true);
      expect(canPaste(), isTrue);

      clipboard = '';
      final state = tester.state<EditableTextState>(editable);
      await state.clipboardStatus.update();
      await tester.pump();
      expect(canPaste(), isFalse);
      expect(reads, 1);
      semantics.dispose();
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{
      TargetPlatform.linux,
    }),
  );
}
