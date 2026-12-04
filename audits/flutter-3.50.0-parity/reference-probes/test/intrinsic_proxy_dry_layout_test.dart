import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

class MeasuredBox extends RenderConstrainedBox {
  MeasuredBox()
    : super(
        additionalConstraints: const BoxConstraints.tightFor(
          width: 55,
          height: 110,
        ),
      );

  @override
  double computeMaxIntrinsicWidth(double height) => 100;

  @override
  double computeMaxIntrinsicHeight(double width) => 200;
}

void main() {
  test('dry intrinsic proxy layout resolves constraints without changing real size', () {
    for (final (proxy, expected, capped) in <(RenderProxyBox, Size, Size)>[
      (
        RenderIntrinsicWidth(stepWidth: 47, stepHeight: 47),
        const Size(141, 235),
        const Size(96, 143),
      ),
      (RenderIntrinsicHeight(), const Size(55, 200), const Size(55, 143)),
    ]) {
      final box = MeasuredBox();
      proxy.child = box;
      const roomy = BoxConstraints(maxWidth: 500, maxHeight: 800);
      const cap = BoxConstraints(maxWidth: 96, maxHeight: 143);
      const tight = BoxConstraints.tightFor(width: 41, height: 72);
      expect(proxy.getDryLayout(roomy), expected);
      proxy.layout(roomy);
      expect(proxy.size, expected);
      expect(box.size, expected);
      expect(proxy.getDryLayout(cap), capped);
      expect(proxy.getDryLayout(tight), tight.smallest);
      expect(proxy.size, expected);
      expect(box.size, expected);
      proxy.layout(cap);
      expect(box.size, capped);
      proxy.child = null;
      box.dispose();
      proxy.dispose();
    }
  });

  test('childless intrinsic proxies report the minimum constraints', () {
    for (final proxy in [RenderIntrinsicWidth(), RenderIntrinsicHeight()]) {
      expect(
        proxy.getDryLayout(
          const BoxConstraints(
            minWidth: 9,
            maxWidth: 50,
            minHeight: 12,
            maxHeight: 60,
          ),
        ),
        const Size(9, 12),
      );
      proxy.dispose();
    }
  });

  test('dry Padding and Align deflate bounds before applying size factors', () {
    final leaf = RenderConstrainedBox(
      additionalConstraints: const BoxConstraints.tightFor(
        width: 20,
        height: 9,
      ),
    );
    final align = RenderPositionedBox(
      alignment: Alignment.bottomRight,
      widthFactor: 1.5,
      heightFactor: 2,
      child: leaf,
    );
    final padding = RenderPadding(
      padding: const EdgeInsets.fromLTRB(3, 5, 7, 11),
      child: align,
    );
    Size? previous;
    for (final (constraints, expected) in [
      (const BoxConstraints(maxWidth: 100, maxHeight: 100), const Size(40, 34)),
      (const BoxConstraints(maxWidth: 31, maxHeight: 27), const Size(31, 27)),
      (
        const BoxConstraints.tightFor(width: 25, height: 31),
        const Size(25, 31),
      ),
      (const BoxConstraints.tightFor(width: 4, height: 8), const Size(4, 8)),
    ]) {
      expect(padding.getDryLayout(constraints), expected);
      if (previous != null) {
        expect(padding.size, previous);
      } else {
        expect(padding.hasSize, false);
      }
      padding.layout(constraints);
      expect(padding.size, expected);
      previous = expected;
    }
    padding.child = null;
    align.child = null;
    leaf.dispose();
    align.dispose();
    padding.dispose();
  });
}
