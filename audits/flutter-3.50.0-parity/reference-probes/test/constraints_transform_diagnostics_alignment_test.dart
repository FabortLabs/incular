import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A constraints transform keeps its render through an alignment update',
    (tester) async {
      const marker = ValueKey('box');
      const leaf = ValueKey('leaf');

      Widget scene(
        AlignmentGeometry alignment,
        TextDirection direction,
        bool hasChild,
      ) {
        return Center(
          child: SizedBox(
            width: 80,
            height: 60,
            child: ConstraintsTransformBox(
              key: marker,
              alignment: alignment,
              textDirection: direction,
              constraintsTransform: ConstraintsTransformBox.unconstrained,
              child: hasChild
                  ? const SizedBox(key: leaf, width: 20, height: 30)
                  : null,
            ),
          ),
        );
      }

      final box = find.byKey(marker);
      final child = find.byKey(leaf);
      await tester.pumpWidget(
        scene(Alignment.center, TextDirection.ltr, false),
      );
      final render = tester.renderObject<RenderConstraintsTransformBox>(box);
      expect(render.alignment, Alignment.center);
      expect(render.textDirection, TextDirection.ltr);
      expect(render.child, isNull);
      await tester.pumpWidget(
        scene(AlignmentDirectional.topStart, TextDirection.rtl, true),
      );
      expect(tester.renderObject(box), same(render));
      expect(render.alignment, AlignmentDirectional.topStart);
      expect(render.textDirection, TextDirection.rtl);
      expect(tester.getSize(child), const Size(20, 30));
      expect(
        tester.getTopLeft(child) - tester.getTopLeft(box),
        const Offset(60, 0),
      );
    },
  );
}
