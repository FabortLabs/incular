import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class Registry implements SelectionRegistrar {
  Selectable? paragraph;

  @override
  void add(Selectable selectable) => paragraph = selectable;

  @override
  void remove(Selectable selectable) {
    if (identical(paragraph, selectable)) paragraph = null;
  }
}

void main() {
  testWidgets(
    'an RTL paragraph distinguishes an inside edge from screen-left outside',
    (tester) async {
      final registry = Registry();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.rtl,
          child: Align(
            alignment: Alignment.topLeft,
            child: RichText(
              textDirection: TextDirection.rtl,
              text: const TextSpan(
                text: 'שלום',
                style: TextStyle(fontSize: 14),
              ),
              selectionRegistrar: registry,
              selectionColor: const Color(0x80808080),
            ),
          ),
        ),
      );
      final render = tester.renderObject<RenderParagraph>(
        find.byType(RichText),
      );
      final selectable = registry.paragraph!;
      final origin = render.localToGlobal(Offset.zero);
      final y = origin.dy + render.size.height / 2;
      final right = origin.dx + render.size.width;
      final left = origin.dx;

      selectable.dispatchSelectionEvent(
        SelectionEdgeUpdateEvent.forStart(
          globalPosition: Offset(right - 0.5, y),
        ),
      );
      selectable.dispatchSelectionEvent(
        SelectionEdgeUpdateEvent.forEnd(globalPosition: Offset(left - 50, y)),
      );
      expect(selectable.value.status, SelectionStatus.collapsed);
      expect(selectable.getSelectedContent()?.plainText, isEmpty);

      selectable.dispatchSelectionEvent(
        SelectionEdgeUpdateEvent.forEnd(globalPosition: Offset(left + 0.5, y)),
      );
      expect(selectable.value.status, SelectionStatus.uncollapsed);
      expect(selectable.getSelectedContent()?.plainText, 'שלום');
    },
  );
}
