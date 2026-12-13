import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a blocked field does not replay an older focus request', (
    tester,
  ) async {
    final first = FocusNode(debugLabel: 'first');
    final editor = FocusNode(debugLabel: 'editor');
    final controller = TextEditingController();
    final changes = <bool>[];
    editor.addListener(() => changes.add(editor.hasPrimaryFocus));
    addTearDown(first.dispose);
    addTearDown(editor.dispose);
    addTearDown(controller.dispose);

    Widget scene({required bool mount, bool allow = true}) {
      return Directionality(
        textDirection: TextDirection.ltr,
        child: Column(
          children: [
            Focus(
              focusNode: first,
              child: const SizedBox.square(dimension: 20),
            ),
            if (mount)
              FocusScope(
                descendantsAreFocusable: allow,
                child: SizedBox(
                  width: 120,
                  height: 24,
                  child: EditableText(
                    controller: controller,
                    focusNode: editor,
                    style: const TextStyle(
                      color: Color(0xff000000),
                      fontSize: 16,
                    ),
                    cursorColor: const Color(0xff000000),
                    backgroundCursorColor: const Color(0xffaaaaaa),
                  ),
                ),
              ),
          ],
        ),
      );
    }

    await tester.pumpWidget(scene(mount: false));
    first.requestFocus();
    await tester.pump();
    expect(first.hasPrimaryFocus, isTrue);

    // Request before attaching: this cannot be granted until the owner
    // mounts, and attaching under a disabled scope discards that request.
    editor.requestFocus();
    expect(editor.hasPrimaryFocus, isFalse);
    await tester.pumpWidget(scene(mount: true, allow: false));
    expect(editor.canRequestFocus, isFalse);
    expect(first.hasPrimaryFocus, isTrue);
    expect(changes.where((hasFocus) => hasFocus), isEmpty);

    await tester.pumpWidget(scene(mount: true));
    expect(editor.canRequestFocus, isTrue);
    expect(first.hasPrimaryFocus, isTrue);
    expect(editor.hasPrimaryFocus, isFalse);
    expect(changes.where((hasFocus) => hasFocus), isEmpty);

    editor.requestFocus();
    await tester.pump();
    expect(editor.hasPrimaryFocus, isTrue);
    expect(first.hasPrimaryFocus, isFalse);
    expect(changes.where((hasFocus) => hasFocus), [true]);
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'typed',
        selection: TextSelection.collapsed(offset: 5),
      ),
    );
    expect(controller.text, 'typed');
  });
}
