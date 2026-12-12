import 'package:flutter/semantics.dart' show SemanticsNode;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'separator labels remain visible but do not occupy item indices',
    (tester) async {
      final semantics = tester.ensureSemantics();
      try {
        for (var count = 0; count <= 4; count++) {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: ListView.separated(
                itemCount: count,
                itemBuilder: (_, index) =>
                    SizedBox(height: 100, child: Text('i$index')),
                separatorBuilder: (_, index) =>
                    SizedBox(height: 10, child: Text('s$index')),
              ),
            ),
          );

          final root =
              tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!;
          final found = <String, int?>{};
          void visit(SemanticsNode node) {
            final label = node.getSemanticsData().label;
            if (label.isNotEmpty) {
              found[label] = node.indexInParent;
            }
            node.visitChildren((child) {
              visit(child);
              return true;
            });
          }

          visit(root);
          expect(found, {
            for (var i = 0; i < count; i++) 'i$i': i,
            for (var i = 0; i < count - 1; i++) 's$i': null,
          });
        }
      } finally {
        semantics.dispose();
      }
    },
  );
}
