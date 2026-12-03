import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final readOnly in [false, true]) {
    testWidgets(
      'editable Android processing returns text (readOnly: $readOnly)',
      (WidgetTester tester) async {
        final seen = <List<Object?>>[];
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.processText,
          (MethodCall call) async {
            switch (call.method) {
              case 'ProcessText.queryTextActions':
                return defaultTargetPlatform == TargetPlatform.android
                    ? {'example/.Transform': 'Transform'}
                    : <String, String>{};
              case 'ProcessText.processTextAction':
                seen.add(List<Object?>.of(call.arguments as List));
                return '星';
            }
            return null;
          },
        );
        addTearDown(
          () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
            SystemChannels.processText,
            null,
          ),
        );
        final controller = TextEditingController(text: 'A 🦀 word!');
        final focus = FocusNode();
        addTearDown(controller.dispose);
        addTearDown(focus.dispose);

        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MediaQuery(
              data: const MediaQueryData(size: Size(800, 600)),
              child: EditableText(
                controller: controller,
                focusNode: focus,
                style: const TextStyle(fontSize: 16),
                cursorColor: const Color(0xFF0000FF),
                backgroundCursorColor: const Color(0xFF808080),
                readOnly: readOnly,
              ),
            ),
          ),
        );
        focus.requestFocus();
        await tester.pump();
        controller.selection = const TextSelection(
          baseOffset: 4,
          extentOffset: 2,
        );
        await tester.pump();
        final state = tester.state<EditableTextState>(
          find.byType(EditableText),
        );
        final items = state.contextMenuButtonItems;
        if (defaultTargetPlatform == TargetPlatform.fuchsia) {
          expect(items.any((item) => item.label == 'Transform'), isFalse);
          expect(
            items.any((item) => item.type == ContextMenuButtonType.share),
            isFalse,
          );
          expect(seen, isEmpty);
          return;
        }
        expect(items.last.label, 'Transform');
        expect(seen, isEmpty);
        items.last.onPressed!.call();
        await tester.pump();
        expect(seen, [
          ['example/.Transform', '🦀', readOnly],
        ]);
        expect(controller.text, readOnly ? 'A 🦀 word!' : 'A 星 word!');
        if (!readOnly) {
          expect(
            controller.selection,
            const TextSelection.collapsed(offset: 3),
          );
        }
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.android,
        TargetPlatform.fuchsia,
      }),
    );
  }
}
