import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the midpoint is exact in float and rounds up in packed ARGB', () {
    const red = WidgetStatePropertyAll<BorderSide?>(
      BorderSide(color: Color(0xffff0000), width: 4),
    );
    const blue = WidgetStatePropertyAll<BorderSide?>(
      BorderSide(color: Color(0xff0000ff), width: 12),
    );
    const states = <WidgetState>{};
    final mid = WidgetStateBorderSide.lerp(red, blue, 0.5)!.resolve(states)!;
    expect(mid.width, 8);
    expect(mid.color.r, 0.5);
    expect(mid.color.b, 0.5);
    expect(mid.color.toARGB32(), 0xff800080);
    expect(mid.color, isSameColorAs(const Color(0xff7f007f)));
    expect(
      WidgetStateBorderSide.lerp(null, blue, 0)!.resolve(states),
      const BorderSide(color: Color(0x000000ff), width: 0),
    );
    expect(WidgetStateBorderSide.lerp(null, null, 0.5), isNull);
    const absent = WidgetStatePropertyAll<BorderSide?>(null);
    expect(
      WidgetStateBorderSide.lerp(absent, absent, 0.5)!.resolve(states),
      isNull,
    );
  });
}
