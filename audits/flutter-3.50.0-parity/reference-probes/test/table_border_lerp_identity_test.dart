import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('lerp retains table corner radius only for the same instance', () {
    final BorderRadius radius = BorderRadius.circular(8);
    const BorderSide ink = BorderSide(color: Color(0xFF0000FF), width: 2);
    TableBorder rounded() => TableBorder(
      top: ink,
      right: ink,
      bottom: ink,
      left: ink,
      borderRadius: radius,
    );

    final TableBorder first = rounded();
    final TableBorder second = rounded();
    expect(first, equals(second));
    expect(identical(first, second), isFalse);
    final TableBorder preserved = TableBorder.lerp(first, first, 0.5)!;
    expect(preserved, same(first));
    expect(preserved.borderRadius, radius);
    final TableBorder separate = TableBorder.lerp(first, second, 0.5)!;
    expect(separate.borderRadius, BorderRadius.zero);
    expect(separate.left, ink);
    expect(separate.right, ink);
    expect(separate.top, ink);
    expect(separate.bottom, ink);
    expect(separate.horizontalInside, BorderSide.none);
    expect(separate.verticalInside, BorderSide.none);
  });
}
