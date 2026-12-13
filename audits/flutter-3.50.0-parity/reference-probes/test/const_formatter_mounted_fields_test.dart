import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Cap extends TextInputFormatter {
  const _Cap();

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) => LengthLimitingTextInputFormatter(
    2,
    maxLengthEnforcement: MaxLengthEnforcement.enforced,
  ).formatEditUpdate(oldValue, newValue);
}

void main() {
  testWidgets('one constant formatter can edit two independent fields', (
    tester,
  ) async {
    const first = _Cap();
    const second = _Cap();
    expect(first, same(second));
    final left = TextEditingController();
    final right = TextEditingController();
    final leftFocus = FocusNode();
    final rightFocus = FocusNode();
    addTearDown(left.dispose);
    addTearDown(right.dispose);
    addTearDown(leftFocus.dispose);
    addTearDown(rightFocus.dispose);
    const leftKey = ValueKey('left editor');
    const rightKey = ValueKey('right editor');
    Widget editor(
      Key key,
      TextEditingController controller,
      FocusNode focus,
      TextInputFormatter formatter,
    ) => EditableText(
      key: key,
      controller: controller,
      focusNode: focus,
      inputFormatters: [formatter],
      style: const TextStyle(fontSize: 14),
      cursorColor: const Color(0xff0000ff),
      backgroundCursorColor: const Color(0xff888888),
    );
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Column(
          children: [
            editor(leftKey, left, leftFocus, first),
            editor(rightKey, right, rightFocus, second),
          ],
        ),
      ),
    );
    await tester.enterText(find.byKey(leftKey), 'a😀b');
    await tester.enterText(find.byKey(rightKey), '你好啊');
    expect(left.text, 'a😀');
    expect(right.text, '你好');
    expect(left.selection.extentOffset, 3);
    expect(right.selection.extentOffset, 2);
    left.text = 'not a user edit';
    expect(left.text, 'not a user edit');
    expect(right.text, '你好');
  });
}
