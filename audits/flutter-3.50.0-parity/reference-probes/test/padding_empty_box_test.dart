import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Padding reserves its insets with and without a mounted child', (
    WidgetTester tester,
  ) async {
    const padding = EdgeInsets.fromLTRB(10, 12, 20, 13);
    const outerKey = Key('padding');
    const childKey = Key('child');
    const child = SizedBox(key: childKey, width: 30, height: 22);
    Widget scene({Widget? child}) => Align(
      alignment: Alignment.topLeft,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 100, maxHeight: 100),
        child: Padding(key: outerKey, padding: padding, child: child),
      ),
    );
    final outer = find.byKey(outerKey);

    await tester.pumpWidget(scene());
    final element = tester.element(outer);
    expect(tester.getSize(outer), const Size(30, 25));
    expect(find.byKey(childKey), findsNothing);

    await tester.pumpWidget(scene(child: child));
    expect(tester.element(outer), same(element));
    expect(tester.getSize(outer), const Size(60, 47));
    expect(tester.getTopLeft(find.byKey(childKey)), const Offset(10, 12));
    expect(tester.getSize(find.byKey(childKey)), const Size(30, 22));

    await tester.pumpWidget(scene());
    expect(tester.element(outer), same(element));
    expect(tester.getSize(outer), const Size(30, 25));
    expect(find.byKey(childKey), findsNothing);
  });
}
