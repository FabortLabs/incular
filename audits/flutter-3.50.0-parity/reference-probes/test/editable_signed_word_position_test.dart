import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Editable word queries keep signed UTF-16 and endpoint affinity', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final controller = TextEditingController(text: 'ab 😀 cd');
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    Future<RenderEditable> render({bool obscure = false}) async {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: EditableText(
            controller: controller,
            focusNode: focus,
            obscureText: obscure,
            style: const TextStyle(fontSize: 10),
            cursorColor: const Color(0xFF000000),
            backgroundCursorColor: const Color(0xFF000000),
          ),
        ),
      );
      return tester.state<EditableTextState>(find.byType(EditableText)).renderEditable;
    }

    final editable = await render();
    TextSelection word(int offset, [TextAffinity affinity = TextAffinity.downstream]) =>
        editable.getWordAtOffset(TextPosition(offset: offset, affinity: affinity));
    expect(() => word(-1, TextAffinity.upstream), throwsAssertionError);
    expect(() => word(-1), throwsAssertionError);
    expect(() => word(0, TextAffinity.upstream), throwsAssertionError);
    expect(word(0), const TextSelection(baseOffset: 0, extentOffset: 2));
    expect(word(2), const TextSelection(baseOffset: 2, extentOffset: 3));
    expect(word(2, TextAffinity.upstream), const TextSelection(baseOffset: 0, extentOffset: 2));
    expect(word(4), const TextSelection(baseOffset: 3, extentOffset: 5));
    expect(word(4, TextAffinity.upstream), const TextSelection(baseOffset: 3, extentOffset: 5));
    expect(word(6), const TextSelection(baseOffset: 6, extentOffset: 8));
    expect(word(8), const TextSelection.collapsed(offset: 8, affinity: TextAffinity.upstream));
    expect(word(99), const TextSelection.collapsed(offset: 8, affinity: TextAffinity.upstream));

    final obscured = await render(obscure: true);
    expect(
      obscured.getWordAtOffset(const TextPosition(offset: -1)),
      const TextSelection(baseOffset: 0, extentOffset: 8),
    );
    expect(
      obscured.getWordAtOffset(const TextPosition(offset: 8)),
      const TextSelection.collapsed(offset: 8, affinity: TextAffinity.upstream),
    );
  });
}
