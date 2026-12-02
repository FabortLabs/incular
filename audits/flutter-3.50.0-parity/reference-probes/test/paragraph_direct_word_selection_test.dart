import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Registrar extends SelectionRegistrar {
  final members = <Selectable>[];

  @override
  void add(Selectable selectable) => members.add(selectable);

  @override
  void remove(Selectable selectable) {
    members.remove(selectable);
  }
}

void main() {
  testWidgets(
    'a direct word event is consumed without overwriting an existing range',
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
                text: 'Hello world',
                style: TextStyle(fontSize: 30),
              ),
            ),
          ),
        ),
      );
      final box = tester.getRect(find.byType(RichText));
      final command = SelectWordSelectionEvent(
        globalPosition: Offset(box.left + box.width / 5, box.center.dy),
      );
      final member = registrar.members.single;
      expect(
        member.dispatchSelectionEvent(const SelectAllSelectionEvent()),
        SelectionResult.none,
      );
      expect(member.getSelectedContent()?.plainText, 'Hello world');
      final before = member.getSelection();
      expect(member.dispatchSelectionEvent(command), SelectionResult.end);
      expect(member.getSelection(), before);
      expect(member.getSelectedContent()?.plainText, 'Hello world');
      expect(
        member.dispatchSelectionEvent(const ClearSelectionEvent()),
        SelectionResult.none,
      );
      expect(member.dispatchSelectionEvent(command), SelectionResult.end);
      expect(member.getSelectedContent()?.plainText, 'Hello');
    },
  );
  testWidgets(
    'a word addressed to the wrong inline fragment returns its direction',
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
                  TextSpan(text: 'Hello'),
                  WidgetSpan(child: SizedBox(width: 20, height: 20)),
                  TextSpan(text: 'World'),
                ],
              ),
            ),
          ),
        ),
      );
      final paragraph = tester.renderObject<RenderParagraph>(
        find.byType(RichText),
      );
      SelectWordSelectionEvent event(int start) {
        final local = paragraph
            .getBoxesForSelection(
              TextSelection(baseOffset: start, extentOffset: start + 5),
            )
            .single
            .toRect()
            .center;
        return SelectWordSelectionEvent(
          globalPosition: paragraph.localToGlobal(local),
        );
      }

      final [first, second] = registrar.members;
      final left = event(0);
      final right = event(6);
      expect(first.dispatchSelectionEvent(left), SelectionResult.end);
      expect(first.getSelectedContent()?.plainText, 'Hello');
      expect(first.dispatchSelectionEvent(right), SelectionResult.next);
      expect(second.dispatchSelectionEvent(left), SelectionResult.previous);
      expect(first.getSelectedContent()?.plainText, 'Hello');
      expect(second.getSelectedContent(), isNull);
    },
  );
}
