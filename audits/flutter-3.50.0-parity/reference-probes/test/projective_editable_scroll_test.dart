import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (coefficient, transformHits) in <(double, bool)>[
    (0, true),
    (0.01, true),
    (0.01, false),
  ]) {
    testWidgets(
      'Touch scrolls an unfocused editor in its hit-test plane ($coefficient, $transformHits)',
      (tester) async {
        final controller = TextEditingController(text: 'X' * 40);
        final focus = FocusNode();
        final scroll = ScrollController();
        addTearDown(controller.dispose);
        addTearDown(focus.dispose);
        addTearDown(scroll.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: Transform(
                transform: Matrix4.identity()..setEntry(3, 1, coefficient),
                transformHitTests: transformHits,
                child: SizedBox(
                  width: 100,
                  child: EditableText(
                    controller: controller,
                    focusNode: focus,
                    scrollController: scroll,
                    style: const TextStyle(fontFamily: 'Ahem', fontSize: 14),
                    cursorColor: const Color(0xff000000),
                    backgroundCursorColor: const Color(0xffffffff),
                  ),
                ),
              ),
            ),
          ),
        );
        final state = tester.state<EditableTextState>(
          find.byType(EditableText),
        );
        Offset point(double x) => transformHits
            ? state.renderEditable.localToGlobal(Offset(x, 7))
            : Offset(x, 7);
        final finger = await tester.startGesture(point(85));
        addTearDown(finger.removePointer);
        await finger.moveTo(point(50));
        await tester.pump(const Duration(milliseconds: 30));
        final afterSlop = scroll.offset;
        await finger.moveTo(point(30));
        await tester.pump(const Duration(milliseconds: 30));
        expect(scroll.offset - afterSlop, closeTo(20, 0.001));
        expect(focus.hasPrimaryFocus, isFalse);
        expect(controller.selection.isValid, isFalse);
        await finger.up();
      },
      variant: TargetPlatformVariant.only(TargetPlatform.android),
    );
  }
}
