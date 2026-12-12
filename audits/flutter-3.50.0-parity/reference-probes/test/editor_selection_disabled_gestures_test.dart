import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _DisabledSelectionDelegate
    implements TextSelectionGestureDetectorBuilderDelegate {
  @override
  final editableTextKey = GlobalKey<EditableTextState>();
  @override
  bool get forcePressEnabled => false;
  @override
  bool get selectionEnabled => false;
}

void main() {
  for (final overlayPreexists in [false, true]) {
    testWidgets(
      'disabled builder release respects overlay state: $overlayPreexists',
      (tester) async {
        final delegate = _DisabledSelectionDelegate();
        final builder = TextSelectionGestureDetectorBuilder(delegate: delegate);
        const text = 'alpha beta gamma';
        final initial = TextSelection.collapsed(
          offset: overlayPreexists ? text.length : 1,
        );
        final controller = overlayPreexists
            ? TextEditingController(text: text)
            : TextEditingController.fromValue(
                TextEditingValue(text: text, selection: initial),
              );
        final focus = FocusNode();
        final changes = <SelectionChangedCause?>[];
        const toolbar = ValueKey<String>('selection-disabled toolbar');
        addTearDown(controller.dispose);
        addTearDown(focus.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Overlay(
              initialEntries: [
                OverlayEntry(
                  builder: (_) => Align(
                    alignment: Alignment.topLeft,
                    child: builder.buildGestureDetector(
                      behavior: HitTestBehavior.translucent,
                      child: EditableText(
                        autofocus: true,
                        key: delegate.editableTextKey,
                        rendererIgnoresPointer: true,
                        focusNode: focus,
                        controller: controller,
                        style: const TextStyle(fontSize: 14),
                        cursorColor: const Color(0xffffffff),
                        backgroundCursorColor: const Color(0xff222222),
                        onSelectionChanged: (_, cause) => changes.add(cause),
                        contextMenuBuilder: (_, _) =>
                            const SizedBox(key: toolbar, width: 12, height: 12),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
        await tester.pump();
        expect(focus.hasFocus, isTrue);
        expect(controller.selection, initial);
        changes.clear();
        final RenderEditable render =
            delegate.editableTextKey.currentState!.renderEditable;
        Offset at(int index) => render.localToGlobal(
          render.getLocalRectForCaret(TextPosition(offset: index)).center,
        );

        final mouse = await tester.startGesture(
          at(2),
          kind: PointerDeviceKind.mouse,
        );
        addTearDown(mouse.removePointer);
        await mouse.moveTo(at(8));
        await tester.pump();
        await mouse.up();
        await tester.pump();
        expect(controller.selection, initial);
        expect(find.byKey(toolbar), findsNothing);

        final cancelled = await tester.startGesture(at(8));
        await tester.pump(const Duration(milliseconds: 510));
        expect(find.byKey(toolbar), findsNothing);
        expect(controller.selection, initial);
        await cancelled.cancel();
        await tester.pump();
        expect(find.byKey(toolbar), findsNothing);

        final released = await tester.startGesture(at(8));
        await tester.pump(const Duration(milliseconds: 510));
        expect(find.byKey(toolbar), findsNothing);
        expect(controller.selection, initial);
        await released.up();
        await tester.pump();
        expect(
          find.byKey(toolbar),
          overlayPreexists ? findsOneWidget : findsNothing,
        );
        expect(focus.hasFocus, isTrue);
        expect(controller.selection, initial);
        expect(changes, isEmpty);
      },
    );
  }
}
