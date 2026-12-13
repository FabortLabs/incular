import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('nullable text styles drop dimensions at the midpoint but fade colors', () {
    const style = TextStyle(
      inherit: false,
      fontSize: 20,
      fontWeight: FontWeight.w800,
      height: 2,
      color: Color(0xffff0000),
      backgroundColor: Color(0xff0000ff),
      decorationColor: Color(0xff00ff00),
    );
    final enter = TextStyle.lerp(null, style, 0.25)!;
    expect(enter.inherit, isFalse);
    expect(enter.fontSize, isNull);
    expect(enter.height, isNull);
    expect(enter.fontWeight, FontWeight.w500);
    expect(enter.color!.a, 0.25);
    expect(enter.backgroundColor!.a, 0.25);
    expect(enter.decorationColor!.a, 0.25);

    final leave = TextStyle.lerp(style, null, 0.25)!;
    expect(leave.fontSize, 20);
    expect(leave.height, 2);
    expect(leave.fontWeight, FontWeight.w700);
    expect(leave.color!.a, 0.75);
    expect(leave.backgroundColor!.a, 0.25);
    expect(leave.decorationColor!.a, 0.75);
  });
}
