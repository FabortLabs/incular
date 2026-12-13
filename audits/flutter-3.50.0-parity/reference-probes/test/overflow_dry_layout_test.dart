import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

class CountedChild extends RenderConstrainedBox {
  CountedChild()
    : super(
        additionalConstraints: const BoxConstraints.tightFor(
          width: 42,
          height: 18,
        ),
      );

  int dryCalls = 0;
  int layoutCalls = 0;

  @override
  Size computeDryLayout(BoxConstraints constraints) {
    dryCalls++;
    return super.computeDryLayout(constraints);
  }

  @override
  void performLayout() {
    layoutCalls++;
    super.performLayout();
  }
}

void main() {
  test(
    'OverflowBox dry and real sizes use the reference inputs for each fit',
    () {
      const bounds = BoxConstraints(maxWidth: 200, maxHeight: 140);
      for (final (fit, dry, live) in [
        (OverflowBoxFit.max, const Size(200, 140), const Size(200, 140)),
        (OverflowBoxFit.deferToChild, const Size(100, 70), const Size(50, 40)),
      ]) {
        final child = RenderConstrainedBox(
          additionalConstraints: const BoxConstraints.tightFor(
            width: 100,
            height: 70,
          ),
        );
        final box = RenderConstrainedOverflowBox(
          fit: fit,
          maxWidth: 50,
          maxHeight: 40,
          child: child,
        );
        expect(box.getDryLayout(bounds), dry);
        expect(box.hasSize, false);
        box.layout(bounds);
        expect(box.size, live);
        expect(box.getDryLayout(bounds), dry);
        expect(box.size, live);
        box.child = null;
        child.dispose();
        box.dispose();
      }
    },
  );

  test('fixed overflow dry size does not measure the child and fractions can be empty', () {
    const bounds = BoxConstraints(
      minWidth: 5,
      maxWidth: 200,
      minHeight: 8,
      maxHeight: 140,
    );
    final child = CountedChild();
    final box = RenderSizedOverflowBox(
      requestedSize: const Size(13, 19),
      child: child,
    );
    expect(box.getDryLayout(bounds), const Size(13, 19));
    expect(child.dryCalls, 0);
    expect(child.layoutCalls, 0);
    box.layout(bounds);
    expect(box.size, const Size(13, 19));
    expect(child.layoutCalls, 1);
    box.child = null;
    child.dispose();
    box.dispose();

    final fraction = RenderFractionallySizedOverflowBox(
      widthFactor: 0.5,
      heightFactor: 0.25,
    );
    expect(fraction.getDryLayout(bounds), const Size(100, 35));
    expect(fraction.hasSize, false);
    fraction.layout(bounds);
    expect(fraction.size, const Size(100, 35));
    fraction.dispose();
  });
}
