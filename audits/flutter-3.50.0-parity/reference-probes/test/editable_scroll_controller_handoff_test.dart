import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a focused editor keeps its position when scroll controllers change',
    (tester) async {
      final text = TextEditingController(
        text: 'XXXXX\nXXXXX\nXXXXX\nXXXXX\nXXXXX',
      );
      final focus = FocusNode();
      final first = ScrollController();
      final second = ScrollController(initialScrollOffset: 3);
      addTearDown(text.dispose);
      addTearDown(focus.dispose);
      addTearDown(first.dispose);
      addTearDown(second.dispose);

      Widget editor(ScrollController? controller) => Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 100,
            child: EditableText(
              controller: text,
              focusNode: focus,
              autofocus: true,
              maxLines: 2,
              scrollController: controller,
              style: const TextStyle(fontSize: 14),
              cursorColor: const Color(0xff000000),
              backgroundCursorColor: const Color(0xffffffff),
            ),
          ),
        ),
      );

      await tester.pumpWidget(editor(first));
      await tester.pump();
      final state = tester.state<EditableTextState>(find.byType(EditableText));
      final selection = text.selection;
      expect(focus.hasPrimaryFocus, isTrue);
      expect(first.hasClients, isTrue);
      expect(first.position.viewportDimension, 28);
      first.jumpTo(28);
      await tester.pump();

      await tester.pumpWidget(editor(second));
      expect(
        tester.state<EditableTextState>(find.byType(EditableText)),
        same(state),
      );
      expect(state.widget.scrollController, same(second));
      expect(first.hasClients, isFalse);
      expect(second.hasClients, isTrue);
      expect(second.offset, 28);

      await tester.pumpWidget(editor(null));
      expect(state.widget.scrollController, isNull);
      expect(second.hasClients, isFalse);
      expect(state.renderEditable.offset.pixels, 28);

      await tester.pumpWidget(editor(second));
      expect(second.offset, 28);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(text.selection, selection);
    },
  );
}
