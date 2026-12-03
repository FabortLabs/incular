import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('default flex leaves no gap and centers the shorter child', (
    tester,
  ) async {
    const flex = ValueKey<String>('default flex');
    const a = ValueKey<String>('short flex child');
    const b = ValueKey<String>('tall flex child');
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: 200, maxHeight: 100),
            child: Flex(
              key: flex,
              direction: Axis.horizontal,
              children: [
                SizedBox(key: a, width: 30, height: 10),
                SizedBox(key: b, width: 20, height: 30),
              ],
            ),
          ),
        ),
      ),
    );
    expect(
      tester.getRect(find.byKey(flex)),
      const Rect.fromLTWH(0, 0, 200, 30),
    );
    expect(tester.getRect(find.byKey(a)), const Rect.fromLTWH(0, 10, 30, 10));
    expect(tester.getRect(find.byKey(b)), const Rect.fromLTWH(30, 0, 20, 30));
  });
}
