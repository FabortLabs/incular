import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Short rows fill exactly the visible and cached window', (WidgetTester tester) async {
    final calls = <int>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListView.builder(
          itemBuilder: (BuildContext context, int index) {
            calls.add(index);
            return SizedBox(key: ValueKey<int>(index), width: 500, height: 10);
          },
        ),
      ),
    );

    expect(calls, List<int>.generate(85, (int i) => i));
    final lastCached = find.byKey(const ValueKey<int>(84), skipOffstage: false);
    expect(tester.getRect(lastCached), const Rect.fromLTWH(0, 840, 800, 10));
    expect(find.byKey(const ValueKey<int>(85), skipOffstage: false), findsNothing);
  });
}
