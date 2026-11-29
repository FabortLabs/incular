// Capture the exact simulator packets for the original platform loops,
// together with the results of the pinned framework's actual raw handler.
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

typedef Step = (LogicalKeyboardKey, bool, PhysicalKeyboardKey?);

const platforms = ['linux', 'android', 'macos', 'fuchsia', 'windows', 'ios'];

void main() {
  testWidgets('capture pinned cross-platform raw events and state transitions', (tester) async {
    final profiles = <Map<String, Object>>[];
    final raw = RawKeyboard.instance;
    final observed = <RawKeyEvent>[];
    final void Function(RawKeyEvent) record = observed.add;
    raw.addListener(record);
    addTearDown(() => raw.removeListener(record));

    Future<void> capture(String scenario, String platform, List<Step> steps) async {
      raw.clearKeysPressed();
      HardwareKeyboard.instance.clearState();
      final events = <Map<String, Object>>[];
      for (final (key, down, physical) in steps) {
        observed.clear();
        final packet = KeyEventSimulator.getKeyData(
          key,
          platform: platform,
          isDown: down,
          physicalKey: physical,
        );
        await ServicesBinding.instance.keyEventManager.handleRawKeyMessage(packet);
        events.add({
          'packet': packet,
          'pressed': raw.keysPressed.map((key) => key.keyId).toList()..sort(),
          'characters': observed.map((event) => event.character).toList(),
        });
      }
      profiles.add({'scenario': scenario, 'platform': platform, 'events': events});
    }

    const shift = LogicalKeyboardKey.shiftLeft;
    const control = LogicalKeyboardKey.controlLeft;
    const a = LogicalKeyboardKey.keyA;
    const fn = LogicalKeyboardKey.fn;
    const f12 = LogicalKeyboardKey.f12;
    for (final platform in platforms) {
      await capture('printable', platform, [
        (a, true, null),
        (LogicalKeyboardKey.backquote, true, null),
      ]);
      await capture('pressed', platform, [
        (shift, true, null),
        (control, true, null),
        (a, true, null),
        (a, false, null),
        (control, false, null),
        (shift, false, null),
        if (platform != 'linux' && platform != 'windows' && platform != 'ios') ...[
          (fn, true, null),
          (f12, true, null),
          (fn, false, null),
          (f12, false, null),
        ],
      ]);
      await capture('early_modifier_release', platform, [
        (shift, true, PhysicalKeyboardKey.shiftLeft),
        (a, true, PhysicalKeyboardKey.keyA),
        (shift, false, PhysicalKeyboardKey.shiftLeft),
        (a, false, PhysicalKeyboardKey.keyA),
      ]);
    }
    for (final platform in [...platforms, 'web']) {
      await capture('nonprintable', platform, [(shift, true, null)]);
    }
    expect(profiles.length, 25);
    expect(profiles.first['events'], isNotEmpty);
    File('raw-keyboard-platform-sequences.json')
        .writeAsStringSync('${const JsonEncoder.withIndent('  ').convert(profiles)}\n');
  }, variant: KeySimulatorTransitModeVariant.rawKeyData());
}
