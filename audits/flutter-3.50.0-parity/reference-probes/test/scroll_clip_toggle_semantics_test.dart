import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'changing the clip of a non-lazy view updates its hidden labels',
    (WidgetTester tester) async {
      final SemanticsHandle handle = tester.ensureSemantics();
      try {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = const Size(800, 800);
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        final ScrollController controller = ScrollController();
        addTearDown(controller.dispose);
        final Widget content = Column(
          children: List<Widget>.generate(
            4,
            (int index) => Semantics(
              container: true,
              label: 'Toggle tile $index',
              child: const SizedBox(width: 200, height: 200),
            ),
          ),
        );
        final Map<String, int> ids = <String, int>{};
        for (final (Clip clip, bool hiddenBelow) in <(Clip, bool)>[
          (Clip.hardEdge, true),
          (Clip.none, false),
          (Clip.antiAlias, true),
        ]) {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Align(
                alignment: Alignment.topLeft,
                child: SizedBox(
                  width: 800,
                  height: 400,
                  child: SingleChildScrollView(
                    controller: controller,
                    clipBehavior: clip,
                    child: content,
                  ),
                ),
              ),
            ),
          );
          expect(controller.offset, 0);
          final SemanticsNode root = tester
              .binding
              .renderViews
              .single
              .owner!
              .semanticsOwner!
              .rootSemanticsNode!;
          final Map<String, SemanticsNode> nodes = <String, SemanticsNode>{};
          bool gather(SemanticsNode node) {
            final String label = node.getSemanticsData().label;
            if (label.startsWith('Toggle tile ')) {
              nodes[label] = node;
            }
            node.visitChildren(gather);
            return true;
          }

          gather(root);
          expect(nodes.length, 4);
          for (int i = 0; i < 4; i++) {
            final String label = 'Toggle tile $i';
            final SemanticsNode node = nodes[label]!;
            expect(node.id, ids.putIfAbsent(label, () => node.id));
            expect(
              node.getSemanticsData().flagsCollection.isHidden,
              hiddenBelow && i >= 2,
            );
          }
        }
      } finally {
        handle.dispose();
      }
    },
  );
}
