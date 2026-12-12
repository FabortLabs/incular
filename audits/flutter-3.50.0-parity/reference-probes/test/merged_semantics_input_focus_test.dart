import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('merged node forwards tap and platform-allowed input focus', (tester) async {
    final semantics = tester.ensureSemantics();
    final focus = FocusNode();
    addTearDown(focus.dispose);
    var taps = 0;
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: MergeSemantics(
          child: Semantics(
            linkUrl: Uri.parse('https://flutter.com'),
            link: true,
            child: Semantics(
              button: true,
              enabled: true,
              focusable: true,
              child: Focus(
                focusNode: focus,
                child: GestureDetector(onTap: () => taps++, child: const Text('test1')),
              ),
            ),
          ),
        ),
      ),
    );

    final node = tester.getSemantics(find.byType(MergeSemantics));
    final owner = tester.binding.pipelineOwner.semanticsOwner!;
    final before = node.getSemanticsData();
    final canDispatchFocus = defaultTargetPlatform != TargetPlatform.iOS;
    expect(before.label, 'test1');
    expect(before.hasFlag(SemanticsFlag.isFocusable), isTrue);
    expect(before.hasFlag(SemanticsFlag.isFocused), isFalse);
    expect(before.hasAction(SemanticsAction.tap), isTrue);
    expect(before.hasAction(SemanticsAction.focus), canDispatchFocus);
    owner.performAction(node.id, SemanticsAction.tap);
    expect(taps, 1);
    owner.performAction(node.id, SemanticsAction.focus);
    await tester.pumpAndSettle();
    expect(focus.hasPrimaryFocus, canDispatchFocus);
    final updated = tester.getSemantics(find.byType(MergeSemantics));
    expect(updated.id, node.id);
    expect(updated.getSemanticsData().hasFlag(SemanticsFlag.isFocused), canDispatchFocus);
    semantics.dispose();
  }, variant: const TargetPlatformVariant({TargetPlatform.android, TargetPlatform.iOS}));
}
