import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('the custom marker consumes shaped width but is not source text', (tester) async {
    final painter = TextPainter(
      text: const TextSpan(
        text: 'XXXXXX',
        style: TextStyle(inherit: false, fontSize: 10, fontFamily: 'Ahem'),
      ),
      textDirection: TextDirection.ltr,
      ellipsis: 'ee',
    );
    painter.layout(maxWidth: 35);
    expect(painter.didExceedMaxLines, isTrue);
    expect(painter.computeLineMetrics().single.width, closeTo(10, 0.001));
    expect(painter.minIntrinsicWidth, closeTo(60, 0.001));
    expect(painter.maxIntrinsicWidth, closeTo(60, 0.001));
    expect(painter.plainText, 'XXXXXX');
    expect(
      painter.getBoxesForSelection(const TextSelection(baseOffset: 0, extentOffset: 1)),
      hasLength(1),
    );
    expect(
      painter.getBoxesForSelection(const TextSelection(baseOffset: 1, extentOffset: 2)),
      isEmpty,
    );

    painter.ellipsis = null;
    painter.layout(maxWidth: 35);
    expect(painter.didExceedMaxLines, isFalse);
    expect(painter.computeLineMetrics(), hasLength(2));
    painter.dispose();
  });

  testWidgets('a capped multi-line marker still permits intrinsic word breaks', (
    tester,
  ) async {
    final painter = TextPainter(
      text: const TextSpan(
        text: 'X X X X X',
        style: TextStyle(inherit: false, fontSize: 10, fontFamily: 'Ahem'),
      ),
      textDirection: TextDirection.ltr,
      maxLines: 2,
      ellipsis: 'ee',
    );
    painter.layout();
    expect(painter.minIntrinsicWidth, closeTo(10, 0.001));
    expect(painter.maxIntrinsicWidth, closeTo(90, 0.001));
    painter.layout(maxWidth: 35);
    expect(painter.didExceedMaxLines, isTrue);
    expect(painter.minIntrinsicWidth, closeTo(10, 0.001));
    expect(painter.maxIntrinsicWidth, closeTo(90, 0.001));
    painter.dispose();
  });

}
