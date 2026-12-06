import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final transformHitTests in [false, true]) {
    testWidgets(
      'Perspectival semantics follow paint: hit tests $transformHitTests',
      (tester) async {
        const child = ValueKey('projected control');
        Widget scene(double strength) => Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: Transform(
              transform: Matrix4.identity()..setEntry(3, 1, strength),
              transformHitTests: transformHitTests,
              child: Semantics(
                key: child,
                label: 'projected control',
                container: true,
                onTap: () {},
                child: const SizedBox.square(dimension: 100),
              ),
            ),
          ),
        );
        int? retainedId;
        for (final strength in [0.01, 0.02]) {
          await tester.pumpWidget(scene(strength));
          final target = tester.renderObject<RenderBox>(find.byKey(child));
          final node = tester.getSemantics(find.byKey(child));
          retainedId ??= node.id;
          expect(node.id, retainedId);
          expect(target.size, const Size(100, 100));

          var transform = Matrix4.identity();
          for (SemanticsNode? part = node; part != null; part = part.parent) {
            if (part.transform case final basis?) {
              transform = basis.clone()..multiply(transform);
            }
          }
          final physical = MatrixUtils.transformRect(transform, node.rect);
          final ratio = tester.view.devicePixelRatio;
          expect(physical.left / ratio, closeTo(0, 0.001));
          expect(physical.top / ratio, closeTo(0, 0.001));
          expect(physical.right / ratio, closeTo(100, 0.001));
          expect(
            physical.bottom / ratio,
            closeTo(100 / (1 + 100 * strength), 0.001),
          );
        }
      },
    );
  }
}
