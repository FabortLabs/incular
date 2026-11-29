import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('an absent star endpoint stays absent instead of making a hairline shape', () {
    const polygon = StarBorder.polygon(
      sides: 6,
      rotation: 30,
      side: BorderSide(width: 6, color: Color(0xff205090)),
    );
    expect(polygon.lerpFrom(null, 0), isNull);
    expect(polygon.lerpTo(null, 1), isNull);
    expect(polygon.lerpFrom(null, 1), same(polygon));
    expect(polygon.lerpTo(null, 0), same(polygon));

    final halfwayIn = polygon.lerpFrom(null, 0.5)! as StarBorder;
    final halfwayOut = polygon.lerpTo(null, 0.5)! as StarBorder;
    expect(halfwayIn, halfwayOut);
    expect(halfwayIn.side.width, 3);
    expect(halfwayIn.points, 6);
    expect(halfwayIn.rotation, closeTo(30, 1e-10));
    expect(halfwayIn, isNot(polygon));
  });
}
