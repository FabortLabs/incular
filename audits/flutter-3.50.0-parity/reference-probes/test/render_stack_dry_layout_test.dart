import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

class CountedOverlay extends RenderConstrainedBox {
  CountedOverlay()
    : super(
        additionalConstraints: const BoxConstraints.tightFor(
          width: 90,
          height: 60,
        ),
      );

  int dryMeasurements = 0;
  int layouts = 0;

  @override
  Size computeDryLayout(BoxConstraints constraints) {
    dryMeasurements++;
    return super.computeDryLayout(constraints);
  }

  @override
  void performLayout() {
    layouts++;
    super.performLayout();
  }
}

void main() {
  test(
    'dry stacks size all non-positioned children without measuring the overlay',
    () {
      const bounds = BoxConstraints(minWidth: 25, maxWidth: 100, maxHeight: 80);
      for (final indexed in [false, true]) {
        for (final (fit, expected) in [
          (StackFit.loose, const Size(25, 25)),
          (StackFit.passthrough, const Size(25, 25)),
          (StackFit.expand, const Size(100, 80)),
        ]) {
          final wide = RenderConstrainedBox(
            additionalConstraints: const BoxConstraints.tightFor(
              width: 21,
              height: 9,
            ),
          );
          final tall = RenderConstrainedBox(
            additionalConstraints: const BoxConstraints.tightFor(
              width: 15,
              height: 25,
            ),
          );
          final overlay = CountedOverlay();
          final children = [wide, tall, overlay];
          final stack = indexed
              ? RenderIndexedStack(
                  textDirection: TextDirection.ltr,
                  index: 0,
                  fit: fit,
                  children: children,
                )
              : RenderStack(
                  textDirection: TextDirection.ltr,
                  fit: fit,
                  children: children,
                );
          (overlay.parentData! as StackParentData)
            ..left = 3
            ..top = 0;

          expect(stack.getDryLayout(bounds), expected);
          expect(stack.hasSize, false);
          expect(overlay.dryMeasurements, 0);
          expect(overlay.layouts, 0);
          stack.layout(bounds);
          expect(stack.size, expected);
          expect(overlay.layouts, 1);
          stack.removeAll();
          for (final child in children) {
            child.dispose();
          }
          stack.dispose();
        }
      }
    },
  );

  test('dry empty and positioned-only stacks follow the incoming bounds', () {
    final stack = RenderStack(textDirection: TextDirection.ltr);
    const bounds = BoxConstraints(
      minWidth: 13,
      maxWidth: 80,
      minHeight: 16,
      maxHeight: 60,
    );
    const unbounded = BoxConstraints(
      minWidth: 13,
      minHeight: 16,
      maxHeight: 60,
    );
    expect(stack.getDryLayout(bounds), const Size(80, 60));
    expect(stack.getDryLayout(unbounded), const Size(13, 16));
    final overlay = CountedOverlay();
    stack.add(overlay);
    (overlay.parentData! as StackParentData).left = 3;
    expect(stack.getDryLayout(bounds), const Size(80, 60));
    expect(() => stack.getDryLayout(unbounded), throwsAssertionError);
    expect(overlay.dryMeasurements, 0);
    stack.remove(overlay);
    overlay.dispose();
    stack.dispose();
  });
}
