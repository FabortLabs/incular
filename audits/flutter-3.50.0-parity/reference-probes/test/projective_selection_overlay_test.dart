import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final strength in [0.0, 0.01]) {
    testWidgets(
      'The nested delegate reports painted selection geometry ($strength)',
      (tester) async {
        final focus = FocusNode();
        addTearDown(focus.dispose);
        final delegate = StaticSelectionContainerDelegate();
        addTearDown(delegate.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Overlay(
              initialEntries: [
                OverlayEntry(
                  builder: (_) => Align(
                    alignment: Alignment.topLeft,
                    child: SelectableRegion(
                      focusNode: focus,
                      selectionControls: emptyTextSelectionControls,
                      child: SelectionContainer(
                        delegate: delegate,
                        child: Transform(
                          transform: Matrix4.identity()
                            ..setEntry(3, 1, strength),
                          child: const Text(
                            'abcdefghij',
                            style: TextStyle(fontFamily: 'Ahem', fontSize: 14),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
        final paragraph = tester.renderObject<RenderParagraph>(
          find.descendant(
            of: find.text('abcdefghij'),
            matching: find.byType(RichText),
          ),
        );
        final from = paragraph.localToGlobal(const Offset(28, 12));
        final to = paragraph.localToGlobal(const Offset(84, 12));
        expect(from.dx, closeTo(28 / (1 + 12 * strength), 0.001));
        expect(to.dx, closeTo(84 / (1 + 12 * strength), 0.001));
        final pointer = await tester.startGesture(
          from,
          kind: PointerDeviceKind.mouse,
        );
        addTearDown(pointer.removePointer);
        await tester.pump();
        await pointer.moveTo(paragraph.localToGlobal(const Offset(56, 12)));
        await tester.pump();
        await pointer.moveTo(to);
        await pointer.up();
        await tester.pump();
        expect(paragraph.selections, [
          const TextSelection(baseOffset: 2, extentOffset: 6),
        ]);
        final geometry = delegate.value;
        final start = geometry.startSelectionPoint!;
        final end = geometry.endSelectionPoint!;
        final rect = geometry.selectionRects.single;
        final divisor = 1 + 14 * strength;
        expect(start.localPosition.dx, closeTo(28 / divisor, 0.001));
        expect(start.localPosition.dy, closeTo(14 / divisor, 0.001));
        expect(end.localPosition.dx, closeTo(84 / divisor, 0.001));
        expect(end.localPosition.dy, closeTo(14 / divisor, 0.001));
        expect(start.lineHeight, 14);
        expect(end.lineHeight, 14);
        expect(rect.left, closeTo(28 / divisor, 0.001));
        expect(rect.top, 0);
        expect(rect.right, closeTo(84, 0.001));
        expect(rect.bottom, closeTo(14 / divisor, 0.001));
      },
    );
  }
}
