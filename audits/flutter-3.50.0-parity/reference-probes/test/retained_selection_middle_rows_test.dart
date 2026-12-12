import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final twoDimensional in [false, true]) {
    testWidgets('All selected rows return (two-dimensional: $twoDimensional)', (
      WidgetTester tester,
    ) async {
      final scroll = ScrollController();
      final focus = FocusNode();
      final region = GlobalKey<SelectableRegionState>();
      addTearDown(scroll.dispose);
      addTearDown(focus.dispose);
      final delegate = TwoDimensionalChildBuilderDelegate(
        maxXIndex: 0,
        maxYIndex: 49,
        builder: (_, cell) => Text('Item ${cell.yIndex}'),
      );
      addTearDown(delegate.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Overlay(
            initialEntries: [
              OverlayEntry(
                builder: (_) => SelectableRegion(
                  key: region,
                  focusNode: focus,
                  selectionControls: emptyTextSelectionControls,
                  child: twoDimensional
                      ? TwoDimensionalScrollable(
                          horizontalDetails:
                              const ScrollableDetails.horizontal(),
                          verticalDetails: ScrollableDetails.vertical(
                            controller: scroll,
                          ),
                          viewportBuilder: (_, vertical, horizontal) =>
                              _Viewport(
                                delegate: delegate,
                                horizontalOffset: horizontal,
                                verticalOffset: vertical,
                              ),
                        )
                      : ListView.builder(
                          controller: scroll,
                          itemExtent: 48,
                          itemCount: 50,
                          itemBuilder: (_, index) => Text('Item $index'),
                        ),
                ),
              ),
            ],
          ),
        ),
      );
      await tester.pump();
      RenderParagraph paragraph(int i) => tester.renderObject(
        find.descendant(
          of: find.text('Item $i'),
          matching: find.byType(RichText),
        ),
      );
      Offset caret(RenderParagraph render, int offset) => render.localToGlobal(
        render.getOffsetForCaret(TextPosition(offset: offset), Rect.zero) +
            const Offset(0, 4),
      );

      final retained = List.generate(4, paragraph);
      final unselected = paragraph(4);
      final gesture = await tester.startGesture(
        caret(retained[0], 2),
        kind: PointerDeviceKind.mouse,
      );
      addTearDown(gesture.removePointer);
      await tester.pump();
      await gesture.moveTo(caret(retained[0], 4));
      await tester.pump();
      await gesture.moveTo(caret(retained[3], 3));
      await gesture.up();
      await tester.pump();
      const selections = [
        TextSelection(baseOffset: 2, extentOffset: 6),
        TextSelection(baseOffset: 0, extentOffset: 6),
        TextSelection(baseOffset: 0, extentOffset: 6),
        TextSelection(baseOffset: 0, extentOffset: 3),
      ];
      for (var i = 0; i < retained.length; i++) {
        expect(retained[i].selections, [selections[i]]);
      }

      scroll.jumpTo(1500);
      await tester.pumpAndSettle();
      for (var i = 0; i < retained.length; i++) {
        if (twoDimensional) {
          RenderObject cell = retained[i];
          while (cell.parentData is! TwoDimensionalViewportParentData) {
            cell = cell.parent!;
          }
          final data = cell.parentData! as TwoDimensionalViewportParentData;
          expect(data.keepAlive, isTrue);
          expect(cell.attached, isTrue);
          final visibleCells = <RenderObject>[];
          cell.parent!.visitChildrenForSemantics(visibleCells.add);
          expect(visibleCells, isNot(contains(cell)));
        } else {
          expect(find.text('Item $i'), findsNothing);
        }
        final hit = tester.hitTestOnBinding(Offset(20, 48.0 * i + 6));
        final hitParkedParagraph = hit.path.any(
          (entry) => identical(entry.target, retained[i]),
        );
        // The 2D base class still uses the last visible paint extent
        // for these kept-alive children, even out of its semantic list.
        expect(hitParkedParagraph, twoDimensional, reason: 'Item $i');
      }
      expect(unselected.attached, isFalse);

      scroll.jumpTo(0);
      await tester.pumpAndSettle();
      for (var i = 0; i < retained.length; i++) {
        expect(paragraph(i), same(retained[i]));
        expect(paragraph(i).selections, [selections[i]]);
      }
      expect(paragraph(4), isNot(same(unselected)));

      scroll.jumpTo(1500);
      await tester.pumpAndSettle();
      region.currentState!.clearSelection();
      await tester.pumpAndSettle();
      expect(scroll.offset, 1500);
      for (final paragraph in retained) {
        expect(paragraph.attached, isFalse);
      }
    });
  }
}

class _Viewport extends TwoDimensionalViewport {
  const _Viewport({
    required super.delegate,
    required super.horizontalOffset,
    required super.verticalOffset,
  }) : super(
         mainAxis: Axis.vertical,
         horizontalAxisDirection: AxisDirection.right,
         verticalAxisDirection: AxisDirection.down,
       );

  @override
  RenderTwoDimensionalViewport createRenderObject(BuildContext context) =>
      _RenderRows(
        delegate: delegate,
        horizontalOffset: horizontalOffset,
        verticalOffset: verticalOffset,
        childManager: context as TwoDimensionalChildManager,
      );
}

class _RenderRows extends RenderTwoDimensionalViewport {
  _RenderRows({
    required super.delegate,
    required super.horizontalOffset,
    required super.verticalOffset,
    required super.childManager,
  }) : super(
         mainAxis: Axis.vertical,
         horizontalAxisDirection: AxisDirection.right,
         verticalAxisDirection: AxisDirection.down,
       );

  @override
  void layoutChildSequence() {
    const rowHeight = 48.0;
    final pixels = verticalOffset.pixels;
    final first = (pixels / rowHeight).floor();
    final last = math.min(50, ((pixels + size.height) / rowHeight).ceil());
    for (var row = first; row < last; row++) {
      final child = buildOrObtainChildFor(
        ChildVicinity(xIndex: 0, yIndex: row),
      )!;
      child.layout(BoxConstraints.tight(Size(size.width, rowHeight)));
      parentDataOf(child).layoutOffset = Offset(0, row * rowHeight - pixels);
    }
    horizontalOffset.applyContentDimensions(0, 0);
    verticalOffset.applyContentDimensions(0, 50 * rowHeight - size.height);
  }
}
