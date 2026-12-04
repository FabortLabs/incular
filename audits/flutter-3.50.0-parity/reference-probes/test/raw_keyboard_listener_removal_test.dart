import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a later raw listener removed in dispatch does not receive the current packet',
    (tester) async {
      final trace = <(String, bool)>[];
      final keyboard = RawKeyboard.instance;
      void removed(RawKeyEvent event) {
        trace.add(('removed', event is RawKeyDownEvent));
      }

      void first(RawKeyEvent event) {
        trace.add(('first', event is RawKeyDownEvent));
        keyboard.removeListener(removed);
      }

      void last(RawKeyEvent event) {
        trace.add(('last', event is RawKeyDownEvent));
      }

      keyboard.addListener(first);
      keyboard.addListener(removed);
      keyboard.addListener(last);
      addTearDown(() {
        keyboard.removeListener(first);
        keyboard.removeListener(removed);
        keyboard.removeListener(last);
      });

      expect(await simulateKeyDownEvent(LogicalKeyboardKey.keyA), false);
      expect(trace, [('first', true), ('last', true)]);
      trace.clear();
      expect(await simulateKeyUpEvent(LogicalKeyboardKey.keyA), false);
      expect(trace, [('first', false), ('last', false)]);
      expect(HardwareKeyboard.instance.physicalKeysPressed, isEmpty);
    },
    variant: KeySimulatorTransitModeVariant.all(),
  );

  testWidgets('hardware handler removal takes effect after the current event', (
    tester,
  ) async {
    final trace = <(String, bool)>[];
    final keyboard = HardwareKeyboard.instance;
    bool removed(KeyEvent event) {
      trace.add(('removed', event is KeyDownEvent));
      return false;
    }

    bool first(KeyEvent event) {
      trace.add(('first', event is KeyDownEvent));
      keyboard.removeHandler(removed);
      return false;
    }

    keyboard.addHandler(first);
    keyboard.addHandler(removed);
    addTearDown(() {
      keyboard.removeHandler(first);
      keyboard.removeHandler(removed);
    });

    expect(await simulateKeyDownEvent(LogicalKeyboardKey.keyA), false);
    expect(trace, [('first', true), ('removed', true)]);
    trace.clear();
    expect(await simulateKeyUpEvent(LogicalKeyboardKey.keyA), false);
    expect(trace, [('first', false)]);
  });
}
