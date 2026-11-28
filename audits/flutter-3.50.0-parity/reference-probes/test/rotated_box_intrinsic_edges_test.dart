import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('RotatedBox intrinsic axes, signed turns, childless bounds and parent forwarding', () {
    final RenderRotatedBox box = RenderRotatedBox(
      quarterTurns: 0,
      child: RenderConstrainedBox(
        additionalConstraints: const BoxConstraints.tightFor(width: 30, height: 70),
      ),
    );
    List<double> intrinsic(RenderBox box) => <double>[
      box.getMinIntrinsicWidth(25),
      box.getMaxIntrinsicWidth(25),
      box.getMinIntrinsicHeight(25),
      box.getMaxIntrinsicHeight(25),
    ];
    for (final int turns in <int>[0, 2, 1, -1, 0]) {
      box.quarterTurns = turns;
      expect(intrinsic(box), turns.isOdd ? <double>[70, 70, 30, 30] : <double>[30, 30, 70, 70]);
    }
    expect(intrinsic(RenderRotatedBox(quarterTurns: 1)), <double>[0, 0, 0, 0]);
    box.quarterTurns = 1;
    final RenderFlex row = RenderFlex(
      direction: Axis.horizontal,
      textDirection: TextDirection.ltr,
      children: <RenderBox>[
        box,
        RenderConstrainedBox(
          additionalConstraints: const BoxConstraints.tightFor(width: 10, height: 40),
        ),
      ],
    );
    expect(row.getMinIntrinsicWidth(100), 80);
    expect(row.getMaxIntrinsicWidth(100), 80);

    final RenderParagraph text = RenderParagraph(
      const TextSpan(text: 'abc def ghi'),
      textDirection: TextDirection.ltr,
    );
    final RenderRotatedBox textBox = RenderRotatedBox(quarterTurns: 1, child: text);
    for (final double cross in <double>[25, 200]) {
      expect(textBox.getMinIntrinsicWidth(cross), text.getMinIntrinsicHeight(cross));
      expect(textBox.getMaxIntrinsicWidth(cross), text.getMaxIntrinsicHeight(cross));
      expect(textBox.getMinIntrinsicHeight(cross), text.getMinIntrinsicWidth(cross));
      expect(textBox.getMaxIntrinsicHeight(cross), text.getMaxIntrinsicWidth(cross));
    }
    expect(textBox.getMinIntrinsicWidth(25), greaterThan(textBox.getMinIntrinsicWidth(200)));
    expect(textBox.getMaxIntrinsicHeight(200), greaterThan(textBox.getMinIntrinsicHeight(200)));
  });
}
