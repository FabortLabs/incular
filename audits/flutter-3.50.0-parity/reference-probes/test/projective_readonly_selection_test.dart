import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A mouse drag selects the glyphs it crosses under perspective', (
    tester,
  ) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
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
                  child: Transform(
                    transform: Matrix4.identity()..setEntry(3, 1, 0.01),
                    child: const Text(
                      'abcdefghij',
                      style: TextStyle(fontFamily: 'Ahem', fontSize: 14),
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
    expect(from.dx, closeTo(25, 0.001));
    expect(to.dx, closeTo(75, 0.001));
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
  });
}
