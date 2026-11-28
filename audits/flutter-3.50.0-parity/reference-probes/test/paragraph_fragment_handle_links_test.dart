import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a faded fragment keeps its two links on visible caret endpoints',
    (tester) async {
      final registrar = _Registrar();
      final start = LayerLink();
      final end = LayerLink();
      Future<void> paragraph(String source, TextOverflow overflow) =>
          tester.pumpWidget(
            Align(
              alignment: Alignment.topLeft,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 100),
                child: RichText(
                  textDirection: TextDirection.ltr,
                  text: TextSpan(
                    text: source,
                    style: const TextStyle(
                      fontFamily: 'Ahem',
                      fontSize: 14,
                      height: 1,
                    ),
                  ),
                  maxLines: 3,
                  overflow: overflow,
                  selectionRegistrar: registrar,
                  selectionColor: const Color(0xaf6694e8),
                ),
              ),
            ),
          );

      await paragraph('a\na\na\na', TextOverflow.fade);
      final original = registrar.fragments.single;
      original.pushHandleLayers(start, end);
      original.dispatchSelectionEvent(const SelectAllSelectionEvent());
      await tester.pump();

      expect(
        start.leader?.offset,
        offsetMoreOrLessEquals(const Offset(0, 14), epsilon: 0.001),
      );
      expect(
        end.leader?.offset,
        offsetMoreOrLessEquals(const Offset(14, 42), epsilon: 0.001),
      );
      original.dispatchSelectionEvent(const ClearSelectionEvent());
      await tester.pump();
      expect(start.leader, isNull);
      expect(end.leader, isNull);

      original.dispatchSelectionEvent(const SelectAllSelectionEvent());
      await tester.pump();
      expect(start.leader, isNotNull);
      expect(end.leader, isNotNull);
      await paragraph('new source', TextOverflow.clip);
      expect(registrar.fragments.single, isNot(same(original)));
      expect(start.leader, isNull);
      expect(end.leader, isNull);
    },
  );
}

class _Registrar implements SelectionRegistrar {
  final fragments = <Selectable>[];

  @override
  void add(Selectable selectable) => fragments.add(selectable);

  @override
  void remove(Selectable selectable) => fragments.remove(selectable);
}
