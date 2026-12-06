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
  testWidgets('changing the callback preserves a mounted raw registration', (
    tester,
  ) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    final trace = <String>[];
    Widget listener(String? label) => RawKeyboardListener(
      focusNode: focus,
      onKey: label == null ? null : (_) => trace.add(label),
      child: const SizedBox(),
    );

    await tester.pumpWidget(listener(null));
    focus.requestFocus();
    await tester.pump();
    expect(focus.hasPrimaryFocus, true);
    void global(RawKeyEvent event) => trace.add('global');
    RawKeyboard.instance.addListener(global);
    addTearDown(() => RawKeyboard.instance.removeListener(global));

    for (final label in <String?>['one', 'two', null, 'three']) {
      await tester.pumpWidget(listener(label));
      expect(focus.hasPrimaryFocus, true);
      final expected = <String>[if (label != null) label, 'global'];
      trace.clear();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.keyA);
      expect(trace, expected);
      trace.clear();
      await tester.sendKeyUpEvent(LogicalKeyboardKey.keyA);
      expect(trace, expected);
    }
  });
}
