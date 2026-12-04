import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'nested raw observers join global listeners in focus registration order',
    (tester) async {
      final outer = FocusNode();
      final inner = FocusNode();
      addTearDown(outer.dispose);
      addTearDown(inner.dispose);
      final keyboard = RawKeyboard.instance;
      final trace = <String>[];
      void early(RawKeyEvent event) => trace.add('early');
      void late(RawKeyEvent event) => trace.add('late');
      keyboard.addListener(early);
      addTearDown(() {
        keyboard.removeListener(early);
        keyboard.removeListener(late);
      });
      await tester.pumpWidget(
        RawKeyboardListener(
          focusNode: outer,
          onKey: (_) => trace.add('outer'),
          child: RawKeyboardListener(
            focusNode: inner,
            onKey: (_) => trace.add('inner'),
            child: const SizedBox(),
          ),
        ),
      );
      inner.requestFocus();
      await tester.pump();
      expect(inner.hasPrimaryFocus, true);
      keyboard.addListener(late);

      Future<void> expectOrder(List<String> order) async {
        trace.clear();
        await tester.sendKeyDownEvent(LogicalKeyboardKey.keyA);
        expect(trace, order);
        trace.clear();
        await tester.sendKeyUpEvent(LogicalKeyboardKey.keyA);
        expect(trace, order);
      }

      await expectOrder(['early', 'outer', 'inner', 'late']);
      outer.requestFocus();
      await tester.pump();
      expect(outer.hasPrimaryFocus, true);
      await expectOrder(['early', 'outer', 'late']);
      inner.requestFocus();
      await tester.pump();
      expect(inner.hasPrimaryFocus, true);
      await expectOrder(['early', 'outer', 'late', 'inner']);
    },
  );
}
