import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'changing a physical model shape keeps the mounted editor focused',
    (WidgetTester tester) async {
      final node = FocusNode();
      final editing = TextEditingController(text: 'A');
      addTearDown(node.dispose);
      addTearDown(editing.dispose);
      var shape = BoxShape.rectangle;
      late StateSetter setState;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox(
              width: 120,
              height: 40,
              child: StatefulBuilder(
                builder: (context, update) {
                  setState = update;
                  return PhysicalModel(
                    shape: shape,
                    borderRadius: const BorderRadius.all(Radius.circular(7)),
                    color: const Color(0xffffffff),
                    clipBehavior: Clip.antiAlias,
                    child: EditableText(
                      controller: editing,
                      focusNode: node,
                      style: const TextStyle(fontSize: 14),
                      cursorColor: const Color(0xff000000),
                      backgroundCursorColor: const Color(0xffffffff),
                    ),
                  );
                },
              ),
            ),
          ),
        ),
      );
      final editor = find.byType(EditableText);
      await tester.showKeyboard(editor);
      await tester.pump();
      final state = tester.state<EditableTextState>(editor);
      final render = state.renderEditable;
      expect(node.hasPrimaryFocus, isTrue);
      for (final (next, value) in [
        (BoxShape.circle, 'AB'),
        (BoxShape.rectangle, 'ABC'),
      ]) {
        setState(() {
          shape = next;
        });
        await tester.pump();
        expect(tester.state<EditableTextState>(editor), same(state));
        expect(state.renderEditable, same(render));
        expect(node.hasPrimaryFocus, isTrue);
        expect(tester.testTextInput.hasAnyClients, isTrue);
        tester.testTextInput.enterText(value);
        await tester.pump();
        expect(editing.text, value);
      }
    },
  );
}
