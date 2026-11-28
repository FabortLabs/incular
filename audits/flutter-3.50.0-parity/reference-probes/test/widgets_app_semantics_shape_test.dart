import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('identify the actual route and focus scope semantics nodes', (
    WidgetTester tester,
  ) async {
    final handle = tester.ensureSemantics();
    const labelKey = ValueKey<String>('label');
    await tester.pumpWidget(
      TestWidgetsApp(
        home: Center(
          child: Semantics(
            key: labelKey,
            label: 'Hello!',
            child: const SizedBox(width: 10, height: 10),
          ),
        ),
      ),
    );
    final SemanticsNode label = tester.getSemantics(find.byKey(labelKey));
    final SemanticsNode scope = tester.getSemantics(
      find.byWidgetPredicate((w) => w is FocusScope && w.debugLabel == 'Navigator Scope'),
    );
    final SemanticsNode shortcuts = tester.getSemantics(
      find.byWidgetPredicate(
        (w) => w is Shortcuts && w.debugLabel == '<Default WidgetsApp Shortcuts>',
      ),
    );
    expect(shortcuts, same(scope));
    final SemanticsNode root = tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!;
    final SemanticsNode activeRoute = label.parent!;
    expect(label.label, 'Hello!');
    expect(activeRoute.parent, same(scope));
    expect(scope.parent, same(root));
    expect(activeRoute.rect, const Rect.fromLTWH(0, 0, 800, 600));
    expect(scope.rect, const Rect.fromLTWH(0, 0, 800, 600));
    handle.dispose();
  });
}
