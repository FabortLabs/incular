import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Changing an explicit boundary keeps its render object', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    const key = ValueKey('moving annotation');
    String publishedLabels() {
      final labels = <String>[];
      void collect(SemanticsNode node) {
        labels.add(node.label);
        node.visitChildren((child) {
          collect(child);
          return true;
        });
      }

      collect(tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!);
      return labels.join('\n');
    }

    Widget scene({required bool excluded, required bool boundary}) =>
        Directionality(
          textDirection: TextDirection.ltr,
          child: Semantics(
            container: true,
            label: 'container',
            child: ExcludeSemantics(
              excluding: excluded,
              child: Semantics(
                key: key,
                container: boundary,
                label: boundary ? 'boundary' : null,
                child: Column(
                  children: [
                    Semantics(label: 'child1'),
                    Semantics(label: 'child2'),
                  ],
                ),
              ),
            ),
          ),
        );
    await tester.pumpWidget(scene(excluded: false, boundary: true));
    final annotation = tester.element(find.byKey(key));
    final render = annotation.renderObject;
    expect(publishedLabels(), contains('boundary'));
    render!.markNeedsSemanticsUpdate();

    await tester.pumpWidget(scene(excluded: true, boundary: false));
    expect(tester.takeException(), isNull);
    expect(tester.element(find.byKey(key)), same(annotation));
    expect(annotation.renderObject, same(render));
    expect(publishedLabels(), isNot(matches(RegExp('boundary|child1|child2'))));

    await tester.pumpWidget(scene(excluded: false, boundary: false));
    expect(tester.takeException(), isNull);
    expect(tester.element(find.byKey(key)), same(annotation));
    expect(annotation.renderObject, same(render));
    expect(publishedLabels(), isNot(contains('boundary')));
    expect(publishedLabels(), contains('child1'));
    expect(publishedLabels(), contains('child2'));
    semantics.dispose();
  });
}
