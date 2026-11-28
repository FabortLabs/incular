import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Tap on a literal link invokes it, while dragging from it selects text', (
    WidgetTester tester,
  ) async {
    final FocusNode focus = FocusNode();
    final TapGestureRecognizer recognizer = TapGestureRecognizer();
    addTearDown(focus.dispose);
    addTearDown(recognizer.dispose);
    int activations = 0;
    String? selected;
    recognizer.onTap = () => activations++;
    await tester.pumpWidget(Directionality(
      textDirection: TextDirection.ltr,
      child: Overlay(initialEntries: <OverlayEntry>[
        OverlayEntry(builder: (_) => Center(
          child: SelectableRegion(
          focusNode: focus,
          selectionControls: emptyTextSelectionControls,
          onSelectionChanged: (SelectedContent? value) => selected = value?.plainText,
          child: Text.rich(TextSpan(
            style: const TextStyle(fontSize: 48.0),
            text: '',
            children: <TextSpan>[
              TextSpan(text: 'link', recognizer: recognizer),
              const TextSpan(text: ' other words'),
            ],
          )),
          ),
        )),
      ]),
    ));
    final RenderParagraph paragraph = tester.renderObject<RenderParagraph>(find.byType(RichText));
    Offset at(int index) {
      final TextBox box = paragraph.getBoxesForSelection(
        TextSelection(baseOffset: index, extentOffset: index + 1),
      ).single;
      final Offset local = Offset(box.left + 1.0, box.toRect().center.dy);
      return paragraph.localToGlobal(local);
    }
    final TestGesture firstTap = await tester.startGesture(at(1), kind: PointerDeviceKind.mouse);
    addTearDown(firstTap.removePointer);
    await firstTap.up();
    await tester.pumpAndSettle();
    expect(activations, 1);
    expect(selected, isNull);
    await tester.pump(const Duration(milliseconds: 350));

    final TestGesture drag = await tester.startGesture(at(1), kind: PointerDeviceKind.mouse);
    addTearDown(drag.removePointer);
    await drag.moveTo(at(10));
    await tester.pumpAndSettle();
    await drag.up();
    await tester.pumpAndSettle();
    expect(activations, 1);
    expect(selected, 'ink other');
    expect(paragraph.selections.single, const TextSelection(baseOffset: 1, extentOffset: 10));
  });
}
