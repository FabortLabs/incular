import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('ListBody selects max or sum for both intrinsic dimensions', () {
    final body = RenderListBody(
      children: <RenderBox>[
        RenderConstrainedBox(
          additionalConstraints: const BoxConstraints.tightFor(width: 10, height: 20),
        ),
        RenderConstrainedBox(
          additionalConstraints: const BoxConstraints.tightFor(width: 30, height: 40),
        ),
      ],
    );
    void check(double width, double height) {
      expect(body.getMinIntrinsicWidth(100), width);
      expect(body.getMaxIntrinsicWidth(0), width);
      expect(body.getMinIntrinsicHeight(100), height);
      expect(body.getMaxIntrinsicHeight(0), height);
    }

    check(30, 40);
    body.axisDirection = AxisDirection.right;
    check(40, 60);
  });
}
