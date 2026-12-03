import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Row and Column are distinct but one generic Flex can turn', (
    tester,
  ) async {
    const localKey = ValueKey('local-child');
    final globalKey = GlobalKey();
    final children = <Widget>[
      const SizedBox(key: localKey, width: 40, height: 20),
      SizedBox(key: globalKey, width: 40, height: 20),
    ];

    Element? lastLocal;
    Element? lastGlobal;
    for (final (child, expected, remount) in [
      (Row(children: children), const Offset(0, 290), false),
      (Column(children: children), const Offset(380, 0), true),
      (
        Flex(direction: Axis.vertical, children: children),
        const Offset(380, 0),
        true,
      ),
      (
        Flex(direction: Axis.horizontal, children: children),
        const Offset(0, 290),
        false,
      ),
    ]) {
      await tester.pumpWidget(
        Directionality(textDirection: TextDirection.ltr, child: child),
      );
      final local = tester.element(find.byKey(localKey));
      final global = tester.element(find.byKey(globalKey));
      expect(tester.getTopLeft(find.byKey(localKey)), expected);
      expect(tester.getSize(find.byKey(localKey)), const Size(40, 20));
      if (lastLocal != null) {
        expect(identical(local, lastLocal), !remount);
        expect(global, same(lastGlobal));
      }
      lastLocal = local;
      lastGlobal = global;
    }
  });
}
