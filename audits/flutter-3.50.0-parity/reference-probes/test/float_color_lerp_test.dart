import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Color.lerp preserves exact alpha before packing', () {
    const blue = Color(0xff0000ff);
    const half = Color.from(alpha: 0.5, red: 0, green: 0, blue: 1);
    expect(Color.lerp(null, blue, 0.5), half);
    expect(Color.lerp(blue, null, 0.5), half);
    expect(half.toARGB32(), 0x800000ff);
    expect(half, isNot(const Color(0x800000ff)));
    expect(Color.lerp(null, null, 0.5), isNull);
    expect(Color.lerp(blue, null, 2), const Color(0x000000ff));
  });

  test('Color.lerp chooses P3 and clamps extrapolated channels afterward', () {
    const black = Color(0xff000000);
    const p3 = Color.from(
      alpha: 0.25,
      red: 0.75,
      green: 0.5,
      blue: 0.25,
      colorSpace: ColorSpace.displayP3,
    );
    const midpoint = Color.from(
      alpha: 0.625,
      red: 0.375,
      green: 0.25,
      blue: 0.125,
      colorSpace: ColorSpace.displayP3,
    );
    expect(Color.lerp(black, p3, 0.5), midpoint);
    expect(Color.lerp(p3, black, 0.5), midpoint);
    expect(
      Color.lerp(black, p3, 2),
      const Color.from(
        alpha: 0,
        red: 1,
        green: 1,
        blue: 0.5,
        colorSpace: ColorSpace.displayP3,
      ),
    );
    expect(
      Color.lerp(black, p3, -1),
      const Color.from(
        alpha: 1,
        red: 0,
        green: 0,
        blue: 0,
        colorSpace: ColorSpace.displayP3,
      ),
    );
  });

  test('Color.lerp rejects extended sRGB inputs in debug mode', () {
    const extended = Color.from(
      alpha: 1,
      red: -0.25,
      green: 0,
      blue: 1,
      colorSpace: ColorSpace.extendedSRGB,
    );
    expect(() => Color.lerp(null, extended, 0.5), throwsAssertionError);
  });
}
