import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A rebuilt flex applies its new share to the retained child', (
    tester,
  ) async {
    final primary = GlobalKey();
    final samples = <double>[];
    var flex = 1;
    final layout = LayoutBuilder(
      builder: (context, constraints) {
        samples.add(constraints.maxHeight);
        return Column(
          children: [
            Expanded(
              flex: flex,
              child: SizedBox(key: primary, height: 100),
            ),
            const Expanded(child: SizedBox()),
          ],
        );
      },
    );
    Widget scene(double height) => Directionality(
      textDirection: TextDirection.ltr,
      child: Row(
        children: [SizedBox(width: 100, height: height, child: layout)],
      ),
    );
    await tester.pumpWidget(scene(100));
    final child = primary.currentContext! as Element;
    final render = child.renderObject;
    expect(tester.getSize(find.byKey(primary)).height, 50);
    flex = 2;
    await tester.pumpWidget(scene(50));
    expect(samples, [100, 50]);
    expect(primary.currentContext, same(child));
    expect(child.renderObject, same(render));
    expect(tester.getSize(find.byKey(primary)).height, closeTo(100 / 3, 0.001));
  });
}
