import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final coefficient in <double>[0.01]) {
    testWidgets(
      'A held editor scroll keeps the contact transform after the camera changes',
      (tester) async {
        final controller = TextEditingController(text: 'X' * 40);
        final focus = FocusNode();
        final scroll = ScrollController();
        final camera = ValueNotifier<double>(coefficient);
        addTearDown(camera.dispose);
        addTearDown(controller.dispose);
        addTearDown(focus.dispose);
        addTearDown(scroll.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: ValueListenableBuilder<double>(
                valueListenable: camera,
                builder: (_, coefficient, child) => Transform(
                  transform: Matrix4.identity()..setEntry(3, 1, coefficient),
                  child: child,
                ),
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
        Offset point(double x) =>
            state.renderEditable.localToGlobal(Offset(x, 7));
        final finger = await tester.startGesture(point(85));
        addTearDown(finger.removePointer);
        await finger.moveTo(point(50));
        await tester.pump(const Duration(milliseconds: 30));
        final afterSlop = scroll.offset;
        final next = point(30);
        camera.value = 0.02;
        await tester.pump();
        expect(point(30).dx, isNot(closeTo(next.dx, 0.001)));
        await finger.moveTo(next);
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
