import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('page traversal uses the mounted editor height and baseline distance', (
    tester,
  ) async {
    final controller = TextEditingController(text: 'aa\na\naa\naaa\n${'aaa\n' * 50}aaaa');
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      TestWidgetsApp(
        home: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 201,
            height: 200,
            child: EditableText(
              controller: controller,
              focusNode: focus,
              style: const TextStyle(fontSize: 10),
              cursorColor: const Color(0xff2196f3),
              backgroundCursorColor: const Color(0xff9e9e9e),
              cursorWidth: 0,
              maxLines: null,
            ),
          ),
        ),
      ),
    );
    final state = tester.state<EditableTextState>(find.byType(EditableText));
    final render = state.renderEditable;
    expect(render.size.height, 200);
    expect(render.preferredLineHeight, 10);
    final firstLine = render.getLocalRectForCaret(const TextPosition(offset: 0));
    final nextLine = render.getLocalRectForCaret(const TextPosition(offset: 3));
    expect(nextLine.top - firstLine.top, 10);
  });
}
