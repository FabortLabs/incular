import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Handles extends EmptyTextSelectionControls
    with TextSelectionHandleControls {}

void main() {
  testWidgets(
    'controller scrolling closes an offscreen mobile toolbar without blurring',
    (WidgetTester tester) async {
      final controller = TextEditingController(
        text: 'hello \n world \n this \n is \n text',
      )..selection = const TextSelection.collapsed(offset: 0);
      final scroll = ScrollController();
      final focus = FocusNode();
      final key = GlobalKey<EditableTextState>();
      const toolbarKey = ValueKey<String>('neutral toolbar');
      addTearDown(controller.dispose);
      addTearDown(scroll.dispose);
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        TestWidgetsApp(
          home: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 180,
              height: 50,
              child: EditableText(
                key: key,
                controller: controller,
                focusNode: focus,
                style: const TextStyle(fontSize: 16, height: 1.4),
                cursorColor: const Color(0xffeeeeee),
                backgroundCursorColor: const Color(0xff333333),
                maxLines: 3,
                scrollController: scroll,
                showSelectionHandles: true,
                selectionControls: _Handles(),
                contextMenuBuilder: (_, _) =>
                    const SizedBox(key: toolbarKey, width: 48, height: 22),
              ),
            ),
          ),
        ),
      );
      final state = key.currentState!;
      await tester.tapAt(const Offset(20, 10));
      state.renderEditable.selectWord(cause: SelectionChangedCause.longPress);
      await tester.pumpAndSettle();
      expect(controller.selection.baseOffset, 0);
      expect(controller.selection.extentOffset, 5);
      expect(state.showToolbar(), isTrue);
      await tester.pumpAndSettle();
      expect(find.byKey(toolbarKey), findsOneWidget);

      scroll.jumpTo(50);
      await tester.pumpAndSettle();
      final mobile =
          defaultTargetPlatform == TargetPlatform.android ||
          defaultTargetPlatform == TargetPlatform.iOS;
      expect(state.selectionOverlay!.toolbarIsVisible, !mobile);
      expect(focus.hasPrimaryFocus, isTrue);
      if (mobile) {
        expect(find.byKey(toolbarKey), findsNothing);
      }

      scroll.jumpTo(0);
      await tester.pumpAndSettle();
      expect(state.selectionOverlay!.toolbarIsVisible, !mobile);
      if (mobile) {
        expect(find.byKey(toolbarKey), findsNothing);
        expect(state.showToolbar(), isTrue);
        await tester.pumpAndSettle();
      }
      expect(find.byKey(toolbarKey), findsOneWidget);
      expect(controller.selection.baseOffset, 0);
      expect(controller.selection.extentOffset, 5);
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{
      TargetPlatform.android,
      TargetPlatform.iOS,
      TargetPlatform.linux,
    }),
  );

  for (final angle in [0.0, math.pi / 2]) {
    testWidgets(
      'a controller jump applies the toolbar policy for a visible selection at angle $angle',
      (WidgetTester tester) async {
        final controller = TextEditingController(
          text: 'line\nabcdefghijklmnop\nmore\nlines',
        );
        final scroll = ScrollController();
        final focus = FocusNode();
        final key = GlobalKey<EditableTextState>();
        const toolbar = ValueKey<String>('rotated toolbar');
        addTearDown(controller.dispose);
        addTearDown(scroll.dispose);
        addTearDown(focus.dispose);
        await tester.pumpWidget(
          TestWidgetsApp(
            home: Center(
              child: Transform.rotate(
                angle: angle,
                child: SizedBox(
                  width: 180,
                  height: 50,
                  child: EditableText(
                    key: key,
                    controller: controller,
                    focusNode: focus,
                    style: const TextStyle(
                      fontFamily: 'Ahem',
                      fontSize: 16,
                      height: 1,
                    ),
                    cursorColor: const Color(0xffeeeeee),
                    backgroundCursorColor: const Color(0xff333333),
                    maxLines: 3,
                    scrollController: scroll,
                    selectionControls: _Handles(),
                    contextMenuBuilder: (_, _) =>
                        const SizedBox(key: toolbar, width: 48, height: 22),
                  ),
                ),
              ),
            ),
          ),
        );
        focus.requestFocus();
        await tester.pumpAndSettle();
        controller.selection = const TextSelection(
          baseOffset: 12,
          extentOffset: 15,
        );
        await tester.pumpAndSettle();
        final state = key.currentState!;
        expect(state.showToolbar(), isTrue);
        await tester.pumpAndSettle();
        expect(find.byKey(toolbar), findsOneWidget);

        scroll.jumpTo(4);
        await tester.pumpAndSettle();
        expect(scroll.offset, 4);
        expect(state.renderEditable.selectionStartInViewport.value, isTrue);
        expect(state.renderEditable.selectionEndInViewport.value, isTrue);
        expect(focus.hasPrimaryFocus, isTrue);
        expect(
          controller.selection,
          const TextSelection(baseOffset: 12, extentOffset: 15),
        );
        final mobile =
            defaultTargetPlatform == TargetPlatform.android ||
            defaultTargetPlatform == TargetPlatform.iOS;
        expect(find.byKey(toolbar), mobile ? findsNothing : findsOneWidget);
      },
      variant: const TargetPlatformVariant(<TargetPlatform>{
        TargetPlatform.android,
        TargetPlatform.iOS,
        TargetPlatform.linux,
      }),
    );
  }
}
