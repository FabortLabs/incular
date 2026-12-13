import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('rich text uses per-line metrics before applying an unforced strut', () {
    const span = TextSpan(
      text: 'Hello\n',
      style: TextStyle(fontSize: 30),
      children: [
        TextSpan(text: 'Second line!\n', style: TextStyle(fontSize: 5)),
        TextSpan(text: 'Third line!\n', style: TextStyle(fontSize: 25)),
      ],
    );
    final natural = TextPainter(text: span, textDirection: TextDirection.ltr)
      ..layout(maxWidth: 200);
    final withStrut = TextPainter(
      text: span,
      strutStyle: const StrutStyle(fontSize: 14, height: 1.1, leading: 0.1),
      textDirection: TextDirection.ltr,
    )..layout(maxWidth: 200);
    final forced = TextPainter(
      text: span,
      strutStyle: const StrutStyle(
        fontSize: 14,
        height: 1.1,
        leading: 0.1,
        forceStrutHeight: true,
      ),
      textDirection: TextDirection.ltr,
    )..layout(maxWidth: 200);
    addTearDown(forced.dispose);
    addTearDown(natural.dispose);
    addTearDown(withStrut.dispose);

    final lines = natural.computeLineMetrics();
    expect(lines.map((line) => line.height), [30, 5, 25, 25, 25]);
    expect(lines.map((line) => line.baseline), [22.5, 33.75, 53.75, 78.75, 103.75]);
    expect(lines.map((line) => line.width), [150, 60, 125, 125, 0]);
    final enlarged = withStrut.computeLineMetrics();
    expect(enlarged.map((line) => line.height), [30, 5, 25, 25, 25]);
    expect(enlarged.map((line) => line.width), [150, 60, 125, 125, 0]);
    expect(enlarged[0].baseline, closeTo(22.5, 0.001));
    expect(enlarged[1].baseline, closeTo(42.45, 0.001));
    expect(enlarged[2].baseline, closeTo(65.75, 0.001));
    expect(enlarged[3].baseline, closeTo(90.75, 0.001));
    expect(enlarged[4].baseline, closeTo(115.75, 0.001));
    final fixed = forced.computeLineMetrics();
    expect(fixed.map((line) => line.height), [30, 5, 25, 25, 25]);
    for (final (i, baseline) in [13.15, 30.15, 47.15, 64.15, 81.15].indexed) {
      expect(fixed[i].baseline, closeTo(baseline, 0.001));
    }
  });
}
