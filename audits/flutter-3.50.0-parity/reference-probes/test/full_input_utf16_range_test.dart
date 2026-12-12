import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('focused platform selection keeps both exact UTF-16 endpoints', (tester) async {
    final controller = TextEditingController(text: '12345');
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
            textAlign: TextAlign.right,
            minLines: 2,
            maxLines: 2,
          ),
        ),
      ),
    );
    await tester.showKeyboard(find.byType(EditableText));
    const family = '👨‍👩‍👦';
    final observed = <TextSelection>[];
    controller.addListener(() => observed.add(controller.selection));
    const selections = [
      TextSelection(baseOffset: 0, extentOffset: 1, isDirectional: true),
      TextSelection(baseOffset: 0, extentOffset: 2, isDirectional: true),
      TextSelection(baseOffset: 1, extentOffset: 0, isDirectional: true),
    ];
    for (final selection in selections) {
      tester.testTextInput.log.clear();
      tester.testTextInput.updateEditingValue(TextEditingValue(text: family, selection: selection));
      await tester.pump();
      expect(controller.text, family);
      expect(controller.selection, selection);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(tester.takeException(), isNull);
      expect(
        tester.testTextInput.log.where((call) => call.method == 'TextInput.setEditingState'),
        isEmpty,
      );
    }
    expect(observed, selections);
  });
}
