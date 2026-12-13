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

  testWidgets('Expanded and tight Flexible share geometry, not local state', (
    tester,
  ) async {
    const localKey = ValueKey('local');
    const neighborKey = ValueKey('neighbor');
    const child = SizedBox(key: localKey, width: 40, height: 20);
    Element? prior;
    for (final (slot, width, remount) in [
      (const Expanded(child: child), 700.0, false),
      (const Flexible(fit: FlexFit.tight, child: child), 700.0, true),
      (const Flexible(fit: FlexFit.loose, child: child), 40.0, false),
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Row(
            children: [
              slot,
              const SizedBox(key: neighborKey, width: 100, height: 20),
            ],
          ),
        ),
      );
      final local = tester.element(find.byKey(localKey));
      expect(tester.getSize(find.byKey(localKey)), Size(width, 20));
      expect(tester.getTopLeft(find.byKey(neighborKey)).dx, width);
      if (prior != null) {
        expect(identical(local, prior), !remount);
      }
      prior = local;
    }
  });

  testWidgets('Tight Flexible is reported as Flexible under Stack', (
    tester,
  ) async {
    for (final (writer, name) in [
      (const Flexible(fit: FlexFit.tight, child: SizedBox()), 'Flexible'),
      (const Expanded(child: SizedBox()), 'Expanded'),
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Stack(children: [writer]),
        ),
      );
      final error = tester.takeException();
      expect(error, isA<FlutterError>());
      expect(error.toString(), contains('$name(flex: 1)'));
      expect(error.toString(), contains('FlexParentData'));
      expect(error.toString(), contains('StackParentData'));
    }
  });
}
