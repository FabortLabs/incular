// Authored probe against the pinned Flutter font weight and TextStyle tweens.
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('weight tweens extrapolate before rounding and clamping', () {
    expect(ui.FontWeight.lerp(null, null, -.5), isNull);
    expect(ui.FontWeight.lerp(const ui.FontWeight(1), const ui.FontWeight(1000), 0)!.value, 100);
    expect(ui.FontWeight.lerp(const ui.FontWeight(1), const ui.FontWeight(1000), 1)!.value, 900);
    expect(ui.FontWeight.lerp(ui.FontWeight.w400, const ui.FontWeight(656), 1 / 512)!.value, 401);

    const normal = TextStyle(fontWeight: FontWeight.w400);
    const bold = TextStyle(fontWeight: FontWeight.w700);
    for (final (t, expected) in <(double, int)>[(-2, 100), (-.5, 250), (1.5, 850), (2, 900)]) {
      expect(ui.FontWeight.lerp(ui.FontWeight.w400, ui.FontWeight.w700, t)!.value, expected);
      expect(TextStyle.lerp(normal, bold, t)!.fontWeight!.value, expected);
      expect(TextStyle.lerp(null, bold, t)!.fontWeight!.value, expected);
      expect(TextStyle.lerp(bold, null, 1 - t)!.fontWeight!.value, expected);
    }
    expect(TextStyle.lerp(const TextStyle(), const TextStyle(color: Color(0xFF00FF00)), .5)!.fontWeight, isNull);
  });
}
