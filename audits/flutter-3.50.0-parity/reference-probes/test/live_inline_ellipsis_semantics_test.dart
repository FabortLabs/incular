import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('truncating a live inline child removes its semantics and hit', (
    WidgetTester tester,
  ) async {
    final handle = tester.ensureSemantics();
    final key = GlobalKey();
    var taps = 0;
    const String label = 'Inline action';
    Widget scene(double width) => Directionality(
      textDirection: TextDirection.ltr,
      child: Align(
        alignment: Alignment.topLeft,
        child: SizedBox(
          width: width,
          child: RichText(
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            text: TextSpan(
              style: const TextStyle(fontFamily: 'Ahem', fontSize: 14),
              children: <InlineSpan>[
                const TextSpan(text: 'abcdefghijklmnopqrst'),
                WidgetSpan(
                  child: GestureDetector(
                    key: key,
                    behavior: HitTestBehavior.opaque,
                    excludeFromSemantics: true,
                    onTap: () => taps++,
                    child: Semantics(
                      container: true,
                      label: label,
                      child: const SizedBox(width: 24, height: 14),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    List<int> publishedActions() {
      final root =
          tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!;
      final matches = <int>[];
      bool visit(SemanticsNode node) {
        if (node.label == label) {
          matches.add(node.id);
        }
        node.visitChildren(visit);
        return true;
      }

      visit(root);
      return matches;
    }

    await tester.pumpWidget(scene(500));
    final target = find.byKey(key);
    final render = tester.renderObject(target);
    final point = tester.getCenter(target);
    final id = publishedActions().single;
    await tester.tapAt(point);
    expect(taps, 1);

    await tester.pumpWidget(scene(90));
    expect(tester.renderObject(target), same(render));
    expect(publishedActions(), isEmpty);
    await tester.tapAt(const Offset(3, 3));
    await tester.tapAt(point);
    expect(taps, 1);

    await tester.pumpWidget(scene(500));
    expect(tester.renderObject(target), same(render));
    expect(tester.getCenter(target), point);
    expect(publishedActions(), <int>[id]);
    await tester.tapAt(point);
    expect(taps, 2);
    handle.dispose();
  });
}
