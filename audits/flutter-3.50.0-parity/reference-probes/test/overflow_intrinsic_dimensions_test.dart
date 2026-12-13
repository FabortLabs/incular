import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

RenderBox _ratio() => RenderAspectRatio(
  aspectRatio: 2,
  child: RenderConstrainedBox(
    additionalConstraints: const BoxConstraints.tightFor(width: 20, height: 10),
  ),
);

void _expectDimensions(
  RenderBox box,
  double height,
  double width,
  double expectedWidth,
  double expectedHeight,
) {
  expect(box.getMinIntrinsicWidth(height), expectedWidth);
  expect(box.getMaxIntrinsicWidth(height), expectedWidth);
  expect(box.getMinIntrinsicHeight(width), expectedHeight);
  expect(box.getMaxIntrinsicHeight(width), expectedHeight);
}

void main() {
  test(
    'fixed overflow reports requested intrinsic size, not the child size',
    () {
      final box = RenderSizedOverflowBox(
        requestedSize: const Size(13, 19),
        child: _ratio(),
      );
      _expectDimensions(box, 80, 100, 13, 19);
      _expectDimensions(box, double.infinity, double.infinity, 13, 19);
      expect(box.hasSize, false);
      box.requestedSize = const Size(17, 23);
      _expectDimensions(box, 80, 100, 17, 23);
      box.layout(const BoxConstraints.tightFor(width: 100, height: 80));
      expect(box.size, const Size(100, 80));
      _expectDimensions(box, 80, 100, 17, 23);
    },
  );

  test(
    'overflow fit and live inner caps do not constrain intrinsic child queries',
    () {
      final box = RenderConstrainedOverflowBox(
        maxWidth: 25,
        maxHeight: 15,
        child: _ratio(),
      );
      _expectDimensions(box, 80, 100, 160, 50);
      final parent = RenderPositionedBox(child: box);
      box.fit = OverflowBoxFit.deferToChild;
      _expectDimensions(box, 80, 100, 160, 50);
      parent.layout(const BoxConstraints(maxWidth: 100, maxHeight: 80));
      expect(box.size, const Size(25, 12.5));
      box.child = null;
      _expectDimensions(box, 80, 100, 0, 0);
    },
  );

  test('fractional intrinsic queries scale the cross axis then undo the queried axis', () {
    final box = RenderFractionallySizedOverflowBox(
      widthFactor: 0.5,
      heightFactor: 0.25,
      child: _ratio(),
    );
    _expectDimensions(box, 80, 100, 80, 100);
    _expectDimensions(box, double.infinity, double.infinity, 40, 40);
    expect(box.hasSize, false);
    box.heightFactor = null;
    _expectDimensions(box, 80, 100, 320, 25);
    box.child = null;
    _expectDimensions(box, 80, 100, 0, 0);
  });
}
