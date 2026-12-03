import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('replacement onAttach can read and drive the existing position', (
    WidgetTester tester,
  ) async {
    final first = ScrollController(initialScrollOffset: 100);
    final attachment = <(double, bool, double, double)>[];
    final next = ScrollController(
      initialScrollOffset: 450,
      onAttach: (position) {
        attachment.add((
          position.pixels,
          position.hasContentDimensions,
          position.viewportDimension,
          position.maxScrollExtent,
        ));
        position.jumpTo(231);
      },
    );
    addTearDown(first.dispose);
    addTearDown(next.dispose);
    const content = ValueKey('content');
    Widget scene(ScrollController controller) => Directionality(
      textDirection: TextDirection.ltr,
      child: SingleChildScrollView(
        controller: controller,
        child: const SizedBox(key: content, width: 800, height: 2000),
      ),
    );
    await tester.pumpWidget(scene(first));
    final position = first.position;
    first.jumpTo(208);
    await tester.pump();
    await tester.pumpWidget(scene(next));
    expect(first.hasClients, isFalse);
    expect(next.position, same(position));
    expect(attachment, [(208.0, true, 600.0, 1400.0)]);
    expect(next.offset, 231);
    expect(tester.getTopLeft(find.byKey(content)), const Offset(0, -231));
  });
}
