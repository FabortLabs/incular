// Authored: the varied-extent search stops at the last existing item.
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'nonempty varied extent lists clip even when shorter than the viewport',
    (tester) async {
      for (final clip in [Clip.hardEdge, Clip.none]) {
        for (final extents in <List<double>>[
          [],
          [100, 200, 250],
          [100, 200, 300],
          [100, 200, 350],
          [0, 0],
        ]) {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: CustomScrollView(
                clipBehavior: clip,
                slivers: [
                  SliverVariedExtentList.builder(
                    itemCount: extents.length,
                    itemExtentBuilder: (index, _) => extents[index],
                    itemBuilder: (_, index) => SizedBox(height: extents[index]),
                  ),
                ],
              ),
            ),
          );
          final viewport = tester.renderObject<RenderViewport>(
            find.byType(Viewport),
          );
          expect(
            viewport.hasVisualOverflow,
            extents.isNotEmpty,
            reason: '$clip, $extents',
          );
          expect(viewport.clipBehavior, clip);
        }
      }
    },
  );
}
