import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a labeled semantic container merges text unless children are explicit',
    (WidgetTester tester) async {
      final handle = tester.ensureSemantics();
      Widget scene(bool explicit) => Directionality(
        textDirection: TextDirection.ltr,
        child: Semantics(
          container: true,
          explicitChildNodes: explicit,
          label: 'parent',
          child: const Column(children: <Widget>[Text('child')]),
        ),
      );

      SemanticsNode labeled(String label) {
        final root =
            tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!;
        final matches = <SemanticsNode>[];
        bool visit(SemanticsNode node) {
          if (node.label == label) {
            matches.add(node);
          }
          node.visitChildren(visit);
          return true;
        }

        visit(root);
        return matches.single;
      }

      await tester.pumpWidget(scene(false));
      final merged = labeled('parent\nchild');
      final children = <SemanticsNode>[];
      merged.visitChildren((node) {
        children.add(node);
        return true;
      });
      expect(children, isEmpty);

      await tester.pumpWidget(scene(true));
      final parent = labeled('parent');
      final child = labeled('child');
      expect(parent.id, merged.id);
      expect(child.parent, same(parent));
      handle.dispose();
    },
  );
}
