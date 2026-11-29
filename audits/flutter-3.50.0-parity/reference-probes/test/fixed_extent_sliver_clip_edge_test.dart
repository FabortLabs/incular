// Authored: fixed and prototype extent lists share the exact viewport clip edge.
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final prototype in [false, true]) {
    testWidgets(
      'fixed-extent viewport clips at the exact end (prototype: $prototype)',
      (tester) async {
        for (final (count, shouldClip) in [
          (0, false),
          (3, false),
          (4, true),
          (5, true),
        ]) {
          final delegate = SliverChildBuilderDelegate(
            (_, _) => const SizedBox(height: 150),
            childCount: count,
          );
          final sliver = prototype
              ? SliverPrototypeExtentList(
                  prototypeItem: const SizedBox(height: 150),
                  delegate: delegate,
                )
              : SliverFixedExtentList(itemExtent: 150, delegate: delegate);
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: CustomScrollView(slivers: [sliver]),
            ),
          );
          final viewport = tester.renderObject<RenderViewport>(
            find.byType(Viewport),
          );
          expect(
            viewport.hasVisualOverflow,
            shouldClip,
            reason: '$count children',
          );
        }
      },
    );
  }
}
