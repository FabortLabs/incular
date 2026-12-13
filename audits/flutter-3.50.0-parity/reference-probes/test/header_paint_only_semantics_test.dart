import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final resize in [false, true]) {
    testWidgets(
      'A paint-only pinned header keeps an unlabeled tagged node ($resize)',
      (tester) async {
        final handle = tester.ensureSemantics();
        try {
          const paintOnly = ColoredBox(
            color: Color(0xff0000ff),
            child: SizedBox(height: 100),
          );
          final body = GlobalKey();
          final controller = ScrollController();
          addTearDown(controller.dispose);
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: CustomScrollView(
                controller: controller,
                slivers: [
                  const SliverToBoxAdapter(child: SizedBox(height: 100)),
                  if (resize)
                    const SliverResizingHeader(
                      minExtentPrototype: SizedBox(height: 100),
                      child: paintOnly,
                    )
                  else
                    const PinnedHeaderSliver(child: paintOnly),
                  SliverToBoxAdapter(
                    child: SizedBox(
                      height: 1200,
                      child: Align(
                        alignment: Alignment.topLeft,
                        child: Text('body', key: body),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          );
          void check(bool pinned) {
            SemanticsNode root = tester.getSemantics(find.byKey(body));
            while (root.parent != null) {
              root = root.parent!;
            }
            var tagged = 0;
            void walk(SemanticsNode node) {
              if (node.tags?.contains(RenderViewport.excludeFromScrolling) ??
                  false) {
                tagged++;
                expect(node.tags, {
                  RenderViewport.excludeFromScrolling,
                  RenderViewport.useTwoPaneSemantics,
                });
                expect(node.getSemanticsData().label, isEmpty);
                expect(node.childrenCount, 0);
              }
              node.visitChildren((child) {
                walk(child);
                return true;
              });
            }

            walk(root);
            expect(tagged, pinned ? 1 : 0);
          }

          check(false);
          controller.jumpTo(120);
          await tester.pump();
          check(true);
        } finally {
          handle.dispose();
        }
      },
    );
  }
}
