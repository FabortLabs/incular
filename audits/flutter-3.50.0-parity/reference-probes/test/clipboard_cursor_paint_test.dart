import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const cursor = Color(0xff2196f3);
const editorKey = ValueKey<String>('editor');
const pasteKey = ValueKey<String>('paste');

void main() {
  for (final (name, platform, text, height, radius) in [
    ('wide', TargetPlatform.android, ' ', null, null),
    ('rounded', TargetPlatform.android, ' ', null, 3.0),
    ('ios default height', TargetPlatform.iOS, 'Hello world!', null, null),
    ('mac default height', TargetPlatform.macOS, 'Hello world!', null, null),
    ('ios explicit height', TargetPlatform.iOS, 'Hello world!', 30.0, null),
    ('mac explicit height', TargetPlatform.macOS, 'Hello world!', 30.0, null),
  ]) {
    testWidgets('clipboard caret paints after a real paste: $name', (tester) async {
      final controller = TextEditingController();
      final focus = FocusNode();
      final previousPlatform = debugDefaultTargetPlatformOverride;
      final previousDeterministic = EditableText.debugDeterministicCursor;
      debugDefaultTargetPlatformOverride = platform;
      EditableText.debugDeterministicCursor = true;
      addTearDown(() {
        controller.dispose();
        focus.dispose();
        debugDefaultTargetPlatformOverride = previousPlatform;
        EditableText.debugDeterministicCursor = previousDeterministic;
      });
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        return switch (call.method) {
          'Clipboard.getData' => {'text': text},
          'Clipboard.hasStrings' => {'value': true},
          _ => null,
        };
      });
      addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

      final changed = <String>[];
      await tester.pumpWidget(
        MediaQuery(
          data: MediaQueryData.fromView(tester.view),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Overlay(
              initialEntries: [
                OverlayEntry(
                  builder: (_) => Column(
                    children: [
                      if (platform != TargetPlatform.android) const SizedBox(height: 10),
                      EditableText(
                        key: editorKey,
                        controller: controller,
                        focusNode: focus,
                        style: const TextStyle(fontFamily: 'Ahem', fontSize: 20, height: 1),
                        cursorColor: cursor,
                        backgroundCursorColor: const Color(0xff9e9e9e),
                        cursorWidth: 15,
                        cursorHeight: height,
                        cursorRadius: radius == null ? null : Radius.circular(radius),
                        onChanged: changed.add,
                        contextMenuBuilder: (_, state) => Align(
                          alignment: Alignment.bottomRight,
                          child: GestureDetector(
                            key: pasteKey,
                            onTap: () => state.pasteText(SelectionChangedCause.toolbar),
                            child: const Text('Paste'),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      );
      final finder = find.byKey(editorKey);
      await tester.longPress(finder);
      final state = tester.state<EditableTextState>(finder);
      state.showToolbar();
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(pasteKey));
      await tester.pump();
      expect(changed, [text]);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(controller.selection, TextSelection.collapsed(offset: text.length));

      final render = state.renderEditable;
      final rect = render.getLocalRectForCaret(TextPosition(offset: text.length));
      final expectedHeight = (height ?? 20) + (platform == TargetPlatform.android ? 0 : 2);
      expect(rect.size, Size(15, expectedHeight));
      expect(rect.left, closeTo(text.length * 20, 0.001));
      expect(rect.top, closeTo((20 - expectedHeight) / 2, 0.001));
      if (radius == null) {
        expect(render, paints..rect(rect: rect, color: cursor));
      } else {
        final rounded = RRect.fromRectAndRadius(rect, Radius.circular(radius));
        expect(render, paints..rrect(rrect: rounded, color: cursor));
      }
    });
  }
}
