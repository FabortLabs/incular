import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Only the literal span under a primary press receives tap, hold, or double tap', (
    WidgetTester tester,
  ) async {
    final List<int> counts = <int>[0, 0, 0, 0];
    final TapGestureRecognizer tap = TapGestureRecognizer()..onTap = () => counts[0]++;
    final LongPressGestureRecognizer hold = LongPressGestureRecognizer()..onLongPress = () => counts[1]++;
    final DoubleTapGestureRecognizer double = DoubleTapGestureRecognizer()..onDoubleTap = () => counts[2]++;
    final DoubleTapGestureRecognizer other = DoubleTapGestureRecognizer()..onDoubleTap = () => counts[3]++;
    addTearDown(tap.dispose);
    addTearDown(hold.dispose);
    addTearDown(double.dispose);
    addTearDown(other.dispose);
    await tester.pumpWidget(
      RichText(
        textDirection: TextDirection.ltr,
        text: TextSpan(
          text: 'plain ',
          children: <TextSpan>[
            TextSpan(text: 'Tap ', recognizer: tap),
            TextSpan(text: 'Hold ', recognizer: hold),
            TextSpan(text: 'Double ', recognizer: double),
            TextSpan(text: 'Other', recognizer: other),
          ],
        ),
      ),
    );
    final RenderParagraph paragraph = tester.renderObject<RenderParagraph>(find.byType(RichText));
    Offset at(int index) {
      final TextBox box = paragraph.getBoxesForSelection(
        TextSelection(baseOffset: index, extentOffset: index + 1),
      ).single;
      return paragraph.localToGlobal(box.toRect().center);
    }
    await tester.tapAt(at(1));
    expect(counts, <int>[0, 0, 0, 0]);
    await tester.tapAt(at(6));
    await tester.longPressAt(at(10));
    expect(counts, <int>[1, 1, 0, 0]);
    await tester.tapAt(at(15));
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tapAt(at(22));
    expect(counts, <int>[1, 1, 0, 0]);
    await tester.pump(const Duration(milliseconds: 400));
    await tester.tapAt(at(15));
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tapAt(at(15));
    expect(counts, <int>[1, 1, 1, 0]);
    await tester.pump(const Duration(milliseconds: 500));
  });
}
