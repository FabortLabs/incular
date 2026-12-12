import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('an odd middle inline child uses the rounded line bottom', (tester) async {
    const paragraph = ValueKey('paragraph');
    const middle = ValueKey('middle');
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: RichText(
            key: paragraph,
            text: const TextSpan(
              text: 'C ',
              style: TextStyle(fontSize: 16),
              children: [
                WidgetSpan(child: SizedBox(width: 48, height: 48)),
                WidgetSpan(
                  alignment: PlaceholderAlignment.middle,
                  child: SizedBox(key: middle, width: 50, height: 55),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    final outer = tester.getRect(find.byKey(paragraph));
    final child = tester.getRect(find.byKey(middle));
    expect(outer.height, 68);
    expect(child.top - outer.top, 13);
    expect(child.size, const Size(50, 55));
  });
}
