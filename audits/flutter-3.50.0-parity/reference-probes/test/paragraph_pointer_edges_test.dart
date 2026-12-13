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
      expect(selectable.value.status, SelectionStatus.none);
      expect(selectable.getSelectedContent(), isNull);
      selectable.dispatchSelectionEvent(const ClearSelectionEvent());
      selectable.dispatchSelectionEvent(
        SelectionEdgeUpdateEvent.forEnd(globalPosition: Offset(left + 0.5, y)),
      );
      expect(selectable.value.status, SelectionStatus.none);
      selectable.dispatchSelectionEvent(const ClearSelectionEvent());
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
  testWidgets('character position moves only the addressed edge', (
    tester,
  ) async {
    final registry = Registry();
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: RichText(
            text: const TextSpan(
              text: 'how are you',
              style: TextStyle(fontSize: 14),
            ),
            selectionRegistrar: registry,
            selectionColor: const Color(0x80808080),
          ),
        ),
      ),
    );
    final selectable = registry.paragraph!;
    expect(
      selectable.dispatchSelectionEvent(
        const SelectWordSelectionEvent(globalPosition: Offset(70, 7)),
      ),
      SelectionResult.end,
    );
    expect(selectable.getSelectedContent()?.plainText, 'are');
    final moves = [
      (
        const SelectionEdgeUpdateEvent.forEnd(globalPosition: Offset(140, 7)),
        SelectionResult.end,
        'are yo',
      ),
      (
        const SelectionEdgeUpdateEvent.forStart(globalPosition: Offset(15, 7)),
        SelectionResult.end,
        'ow are yo',
      ),
      (
        const SelectionEdgeUpdateEvent.forEnd(globalPosition: Offset(200, 7)),
        SelectionResult.next,
        'ow are you',
      ),
      (
        const SelectionEdgeUpdateEvent.forEnd(globalPosition: Offset(200, -5)),
        SelectionResult.previous,
        'h',
      ),
      (
        const SelectionEdgeUpdateEvent.forStart(
          globalPosition: Offset(15, 100),
        ),
        SelectionResult.next,
        'how are you',
      ),
    ];
    for (final (event, result, text) in moves) {
      expect(
        selectable.dispatchSelectionEvent(event),
        result,
        reason: event.globalPosition.toString(),
      );
      expect(
        selectable.getSelectedContent()?.plainText,
        text,
        reason: event.globalPosition.toString(),
      );
    }
  });
  testWidgets(
    'word-edge crossing retains the word that anchored the selection',
    (tester) async {
      final registry = Registry();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: RichText(
              text: const TextSpan(
                text: 'how are you',
                style: TextStyle(fontSize: 14),
              ),
              selectionRegistrar: registry,
              selectionColor: const Color(0x80808080),
            ),
          ),
        ),
      );
      final selectable = registry.paragraph!;
      final events = [
        const SelectWordSelectionEvent(globalPosition: Offset(70, 7)),
        const SelectionEdgeUpdateEvent.forEnd(
          globalPosition: Offset(133, 7),
          granularity: TextGranularity.word,
        ),
        const SelectionEdgeUpdateEvent.forEnd(
          globalPosition: Offset(21, 7),
          granularity: TextGranularity.word,
        ),
        const SelectionEdgeUpdateEvent.forEnd(
          globalPosition: Offset(77, 7),
          granularity: TextGranularity.word,
        ),
        const SelectionEdgeUpdateEvent.forStart(
          globalPosition: Offset(7, 7),
          granularity: TextGranularity.word,
        ),
        const SelectionEdgeUpdateEvent.forStart(
          globalPosition: Offset(133, 7),
          granularity: TextGranularity.word,
        ),
      ];
      const expected = [
        (SelectionResult.end, 'are', 4, 7),
        (SelectionResult.next, 'are you', 4, 11),
        (SelectionResult.previous, 'how are', 7, 0),
        (SelectionResult.end, 'are', 7, 4),
        (SelectionResult.previous, 'how are', 0, 7),
        (SelectionResult.next, 'are you', 11, 4),
      ];
      for (final (i, event) in events.indexed) {
        final (result, content, start, end) = expected[i];
        expect(
          selectable.dispatchSelectionEvent(event),
          result,
          reason: 'step $i',
        );
        expect(
          selectable.getSelectedContent()?.plainText,
          content,
          reason: 'step $i',
        );
        expect(
          selectable.getSelection()?.startOffset,
          start,
          reason: 'step $i',
        );
        expect(selectable.getSelection()?.endOffset, end, reason: 'step $i');
      }
      selectable.dispatchSelectionEvent(const ClearSelectionEvent());
      expect(
        selectable.dispatchSelectionEvent(
          const SelectionEdgeUpdateEvent.forStart(
            globalPosition: Offset(77, 7),
            granularity: TextGranularity.word,
          ),
        ),
        SelectionResult.end,
      );
      expect(selectable.getSelection(), isNull);
      expect(
        selectable.dispatchSelectionEvent(
          const SelectionEdgeUpdateEvent.forEnd(
            globalPosition: Offset(133, 7),
            granularity: TextGranularity.word,
          ),
        ),
        SelectionResult.next,
      );
      expect(selectable.getSelectedContent()?.plainText, ' you');
      expect(selectable.getSelection()?.startOffset, 7);
    },
  );
}
