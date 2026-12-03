import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a centered Stack survives a zero physical view and recovery', (
    WidgetTester tester,
  ) async {
    addTearDown(tester.view.reset);
    tester.view.devicePixelRatio = 1.0;
    tester.view.physicalSize = Size.zero;
    await tester.pumpWidget(
      const Directionality(
        textDirection: TextDirection.ltr,
        child: Center(child: Stack(children: <Widget>[Placeholder()])),
      ),
    );
    final stack = find.byType(Stack);
    final placeholder = find.byType(Placeholder);
    final originalStack = tester.renderObject(stack);
    final originalPlaceholder = tester.renderObject(placeholder);
    void check(Size size) {
      for (final finder in [stack, placeholder]) {
        expect(tester.getSize(finder), size);
        expect(tester.getTopLeft(finder), Offset.zero);
      }
      expect(tester.renderObject(stack), same(originalStack));
      expect(tester.renderObject(placeholder), same(originalPlaceholder));
      expect(tester.takeException(), isNull);
    }

    check(Size.zero);
    tester.view.devicePixelRatio = 2.0;
    tester.view.physicalSize = const Size(1600, 1200);
    await tester.pump();
    check(const Size(800, 600));
    tester.view.physicalSize = Size.zero;
    await tester.pump();
    check(Size.zero);
  });
}
