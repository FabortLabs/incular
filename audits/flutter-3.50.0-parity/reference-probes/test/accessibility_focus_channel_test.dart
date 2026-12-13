import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('accessibility focus notifies only on a changed incoming ID', (
    WidgetTester tester,
  ) async {
    final focus = ServicesBinding.instance.accessibilityFocus;
    final original = focus.value;
    focus.value = null;
    final observed = <int?>[];
    void observe() => observed.add(focus.value);
    focus.addListener(observe);
    Future<void> send(String kind, int node) async {
      await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        SystemChannels.accessibility.name,
        SystemChannels.accessibility.codec.encodeMessage(<String, Object>{
          'type': kind,
          'nodeId': node,
        }),
        (_) {},
      );
    }

    try {
      expect(focus.value, isNull);
      await send('didGainFocus', 5);
      await send('didGainFocus', 5);
      await send('focus', 3);
      await send('didLoseFocus', 5);
      expect(focus.value, 5);
      await send('didGainFocus', 8);
      expect(observed, <int>[5, 8]);
    } finally {
      focus.removeListener(observe);
      focus.value = original;
    }
  });
}
