import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('focused editing uses the raw UTF-16 caret origin', (
    tester,
  ) async {
    final controller = TextEditingController(text: 'before');
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      MediaQuery(
        data: const MediaQueryData(),
        child: Directionality(
          textDirection: TextDirection.ltr,
          child: EditableText(
            controller: controller,
            focusNode: focus,
            style: const TextStyle(fontFamily: 'FlutterTest'),
            cursorColor: const Color(0xff000000),
            backgroundCursorColor: const Color(0xff666666),
          ),
        ),
      ),
    );
    await tester.showKeyboard(find.byType(EditableText));
    final observed = <TextSelection>[];
    controller.addListener(() => observed.add(controller.selection));
    Future<void> move(int offset, TextAffinity affinity) async {
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: 'a🦄z',
          selection: TextSelection.collapsed(
            offset: offset,
            affinity: affinity,
          ),
        ),
      );
      await tester.pump();
    }

    await move(2, TextAffinity.upstream);
    expect(
      controller.selection,
      const TextSelection.collapsed(offset: 2, affinity: TextAffinity.upstream),
    );
    await move(2, TextAffinity.downstream);
    expect(
      controller.selection,
      const TextSelection.collapsed(offset: 2, affinity: TextAffinity.upstream),
    );
    expect(observed, hasLength(1));

    // Offset 1 shares the same safe UTF-8 edge as offset 2 with upstream
    // affinity. Flutter uses the actual code-unit origin, not that edge.
    await move(1, TextAffinity.downstream);
    expect(controller.selection, const TextSelection.collapsed(offset: 1));
    expect(observed, hasLength(2));
    await move(2, TextAffinity.downstream);
    expect(controller.selection, const TextSelection.collapsed(offset: 2));
    expect(observed, hasLength(3));
    expect(focus.hasPrimaryFocus, isTrue);
  });
}
