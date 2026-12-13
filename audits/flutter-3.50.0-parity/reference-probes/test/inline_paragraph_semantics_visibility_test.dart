import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('inline accessibility child follows its placed box', (
    tester,
  ) async {
    final enabled = tester.ensureSemantics();
    const key = ValueKey('paragraph');
    Widget scene(double height, {int? maxLines}) => Directionality(
      textDirection: TextDirection.ltr,
      child: Align(
        alignment: Alignment.topLeft,
        child: RichText(
          key: key,
          maxLines: maxLines,
          text: TextSpan(
            children: [
              const TextSpan(text: 'A', semanticsIdentifier: 'leading'),
              WidgetSpan(
                child: SizedBox(
                  width: height,
                  height: height,
                  child: Semantics(
                    label: 'inside',
                    container: true,
                    child: const SizedBox.expand(),
                  ),
                ),
              ),
              const TextSpan(text: 'C', semanticsIdentifier: 'trailing'),
            ],
          ),
        ),
      ),
    );

    List<String> present() {
      final seen = <String>[];
      void visit(SemanticsNode node) {
        if (node.label.isNotEmpty) seen.add(node.label);
        node.visitChildren((child) {
          visit(child);
          return true;
        });
      }

      visit(tester.getSemantics(find.byKey(key)));
      return seen;
    }

    try {
      await tester.pumpWidget(scene(18));
      expect(present(), <String>['A', 'inside', 'C']);
      await tester.pumpWidget(scene(0));
      expect(present(), <String>['A', 'C']);
      await tester.pumpWidget(scene(18));
      expect(present(), <String>['A', 'inside', 'C']);
    } finally {
      enabled.dispose();
    }
  });

  testWidgets('a truncated text span does not publish a semantic child', (
    tester,
  ) async {
    final enabled = tester.ensureSemantics();
    try {
      const paragraph = ValueKey('paragraph');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: RichText(
              key: paragraph,
              maxLines: 1,
              text: TextSpan(
                children: [
                  TextSpan(text: 'B', semanticsIdentifier: 'b'),
                  TextSpan(text: 'C', semanticsIdentifier: 'c'),
                  TextSpan(text: '\n'),
                  TextSpan(text: 'A', semanticsIdentifier: 'a'),
                ],
              ),
            ),
          ),
        ),
      );
      final labels = <String>[];
      void visit(SemanticsNode node) {
        if (node.label.trim().isNotEmpty) labels.add(node.label);
        node.visitChildren((child) {
          visit(child);
          return true;
        });
      }

      visit(tester.getSemantics(find.byKey(paragraph)));
      expect(labels, ['B', 'C']);
    } finally {
      enabled.dispose();
    }
  });
}
