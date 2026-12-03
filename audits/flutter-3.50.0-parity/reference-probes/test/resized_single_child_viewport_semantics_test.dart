import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'resizing a non-lazy scroll view updates visibility without removing labels',
    (WidgetTester tester) async {
      final SemanticsHandle handle = tester.ensureSemantics();
      try {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = const Size(800, 600);
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        final ScrollController controller = ScrollController();
        addTearDown(controller.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: SingleChildScrollView(
              controller: controller,
              child: Column(
                children: List<Widget>.generate(
                  5,
                  (int index) => Semantics(
                    container: true,
                    label: 'Resize tile $index',
                    child: const SizedBox(width: 200, height: 200),
                  ),
                ),
              ),
            ),
          ),
        );
        final Map<String, int> retained = <String, int>{};
        for (final (double height, int visibleCount) in <(double, int)>[
          (600, 3),
          (400, 2),
          (600, 3),
        ]) {
          tester.view.physicalSize = Size(800, height);
          await tester.pump();
          expect(controller.offset, 0);
          final SemanticsNode root = tester
              .binding
              .renderViews
              .single
              .owner!
              .semanticsOwner!
              .rootSemanticsNode!;
          final Map<String, SemanticsNode> found = <String, SemanticsNode>{};
          bool gather(SemanticsNode node) {
            final String label = node.getSemanticsData().label;
            if (label.startsWith('Resize tile ')) {
              found[label] = node;
            }
            node.visitChildren(gather);
            return true;
          }

          gather(root);
          expect(found.length, 5);
          for (int i = 0; i < 5; i++) {
            final String label = 'Resize tile $i';
            final SemanticsNode node = found[label]!;
            expect(
              node.getSemanticsData().flagsCollection.isHidden,
              i >= visibleCount,
            );
            expect(node.id, retained.putIfAbsent(label, () => node.id));
          }
        }
      } finally {
        handle.dispose();
      }
    },
  );
}
