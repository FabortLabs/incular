import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Crop extends CustomClipper<Rect> {
  const _Crop();

  @override
  Rect getClip(Size size) => const Rect.fromLTRB(10, 20, 60, 60);

  @override
  Rect getApproximateClipRect(Size size) => getClip(size);

  @override
  bool shouldReclip(_Crop oldClipper) => false;
}

void main() {
  for (final clipping in [Clip.none, Clip.hardEdge]) {
    testWidgets(
      'A clip inside perspective is published in paint space: $clipping',
      (tester) async {
        const child = ValueKey('clipped projected control');
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: Transform(
                transform: Matrix4.identity()..setEntry(3, 1, 0.01),
                child: ClipRect(
                  clipBehavior: clipping,
                  clipper: const _Crop(),
                  child: Semantics(
                    key: child,
                    label: 'clipped projected control',
                    container: true,
                    onTap: () {},
                    child: const SizedBox.square(dimension: 100),
                  ),
                ),
              ),
            ),
          ),
        );

        final node = tester.getSemantics(find.byKey(child));
        expect(tester.getSize(find.byKey(child)), const Size(100, 100));
        var transform = Matrix4.identity();
        for (SemanticsNode? part = node; part != null; part = part.parent) {
          if (part.transform case final basis?) {
            transform = basis.clone()..multiply(transform);
          }
        }
        final physical = MatrixUtils.transformRect(transform, node.rect);
        final ratio = tester.view.devicePixelRatio;
        final actual = Rect.fromLTRB(
          physical.left / ratio,
          physical.top / ratio,
          physical.right / ratio,
          physical.bottom / ratio,
        );
        // The framework projects the approximate clip into the parent's
        // space, maps its bounding rectangle back to the child, then
        // publishes the trimmed local rectangle through the transform.
        final expected = clipping == Clip.none
            ? const Rect.fromLTRB(0, 0, 100, 50)
            : const Rect.fromLTRB(4.6875, 20 / 1.2, 80 / 1.2, 37.5);
        expect(actual.left, closeTo(expected.left, 0.001));
        expect(actual.top, closeTo(expected.top, 0.001));
        expect(actual.right, closeTo(expected.right, 0.001));
        expect(actual.bottom, closeTo(expected.bottom, 0.001));
      },
    );
  }
}
