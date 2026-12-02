import 'package:flutter/foundation.dart' show FlutterError;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Zero flex is fixed and authored spacing occupies the main axis', (
    tester,
  ) async {
    const rowKey = ValueKey('row');
    const firstKey = ValueKey('first');
    const secondKey = ValueKey('second');
    Widget scene(double width, int secondFactor) {
      return Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: width,
            height: 30,
            child: Row(
              key: rowKey,
              spacing: 15,
              children: [
                const Flexible(
                  flex: 0,
                  child: SizedBox(key: firstKey, width: 20, height: 10),
                ),
                Flexible(
                  flex: secondFactor,
                  child: const SizedBox(key: secondKey, width: 30, height: 10),
                ),
              ],
            ),
          ),
        ),
      );
    }

    await tester.pumpWidget(scene(100, 1));
    expect(tester.getSize(find.byKey(rowKey)).width, 100);
    expect(tester.getTopLeft(find.byKey(secondKey)).dx, 35);
    expect(tester.getBottomRight(find.byKey(secondKey)).dx, 65);
    expect(tester.takeException(), isNull);

    await tester.pumpWidget(scene(60, 0));
    expect(tester.getSize(find.byKey(rowKey)).width, 60);
    expect(tester.getSize(find.byKey(firstKey)).width, 20);
    expect(tester.getBottomRight(find.byKey(secondKey)).dx, 65);
    final error = tester.takeException()! as FlutterError;
    expect(error.diagnostics.first.toString(), 'A RenderFlex overflowed by 5.0 pixels on the right.');
  });
}
