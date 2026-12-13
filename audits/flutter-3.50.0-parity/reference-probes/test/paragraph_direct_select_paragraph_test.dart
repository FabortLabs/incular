import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Registrar extends SelectionRegistrar {
  final members = <Selectable>[];

  @override
  void add(Selectable selectable) => members.add(selectable);

  @override
  void remove(Selectable selectable) => members.remove(selectable);
}

void main() {
  testWidgets(
    'paragraph command replaces a larger range and includes the break',
    (WidgetTester tester) async {
      final registrar = _Registrar();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: RichText(
              selectionRegistrar: registrar,
              selectionColor: const Color(0xff0000ff),
              text: const TextSpan(
                text: 'Alpha\nBeta',
                style: TextStyle(fontSize: 30),
              ),
            ),
          ),
        ),
      );
      final paragraph = tester.renderObject<RenderParagraph>(
        find.byType(RichText),
      );
      final member = registrar.members.single;
      final first = paragraph
          .getBoxesForSelection(
            const TextSelection(baseOffset: 1, extentOffset: 2),
          )
          .single
          .toRect()
          .center;
      member.dispatchSelectionEvent(const SelectAllSelectionEvent());
      expect(member.getSelectedContent()?.plainText, 'Alpha\nBeta');
      expect(
        member.dispatchSelectionEvent(
          SelectParagraphSelectionEvent(
            globalPosition: paragraph.localToGlobal(first),
          ),
        ),
        SelectionResult.end,
      );
      expect(member.getSelectedContent()?.plainText, 'Alpha\n');
      expect(member.getSelection()?.endOffset, 6);
    },
  );

  testWidgets(
    'paragraph command clips fragments and absorb ignores the point',
    (WidgetTester tester) async {
      final registrar = _Registrar();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: RichText(
              selectionRegistrar: registrar,
              selectionColor: const Color(0xff0000ff),
              text: const TextSpan(
                style: TextStyle(fontSize: 30),
                children: <InlineSpan>[
                  TextSpan(text: 'Before\nHello'),
                  WidgetSpan(child: SizedBox(width: 20, height: 20)),
                  TextSpan(text: 'World\nAfter'),
                ],
              ),
            ),
          ),
        ),
      );
      final paragraph = tester.renderObject<RenderParagraph>(
        find.byType(RichText),
      );
      Offset position(int index) {
        final box = paragraph
            .getBoxesForSelection(
              TextSelection(baseOffset: index, extentOffset: index + 1),
            )
            .single;
        return paragraph.localToGlobal(box.toRect().center);
      }

      final [first, second] = registrar.members;
      final sameParagraph = SelectParagraphSelectionEvent(
        globalPosition: position(15),
      );
      final otherParagraph = SelectParagraphSelectionEvent(
        globalPosition: position(21),
      );
      expect(first.dispatchSelectionEvent(sameParagraph), SelectionResult.next);
      expect(first.getSelectedContent()?.plainText, 'Hello');
      expect(
        first.dispatchSelectionEvent(otherParagraph),
        SelectionResult.next,
      );
      expect(first.getSelectedContent()?.plainText, 'Hello');
      expect(second.dispatchSelectionEvent(sameParagraph), SelectionResult.end);
      expect(second.getSelectedContent()?.plainText, 'World\n');
      expect(
        second.dispatchSelectionEvent(
          SelectParagraphSelectionEvent(globalPosition: position(1)),
        ),
        SelectionResult.previous,
      );
      expect(second.getSelectedContent()?.plainText, 'World\n');
      expect(
        second.dispatchSelectionEvent(
          SelectParagraphSelectionEvent(
            globalPosition: position(1),
            absorb: true,
          ),
        ),
        SelectionResult.next,
      );
      expect(second.getSelectedContent()?.plainText, 'World\nAfter');
    },
  );
}
