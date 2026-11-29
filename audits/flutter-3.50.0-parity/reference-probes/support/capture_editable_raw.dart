import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'editable_text_utils.dart';

/// Observes the pinned editable test's real keyboard ingress. The test's
/// assertions and helper-driven keyboard gestures are not replaced.
class EditableRawCapture {
  EditableRawCapture(this.controller, this.platform, this.mode) {
    HardwareKeyboard.instance.addHandler(recordTyped);
    SystemChannels.keyEvent.setMessageHandler((Object? message) async {
      final raw = Map<String, dynamic>.of(message! as Map<String, dynamic>);
      final result = await ServicesBinding.instance.keyEventManager
          .handleRawKeyMessage(raw);
      _packets?.add({'raw': raw, 'typed': List.of(_typed)});
      _typed.clear();
      return result;
    });
  }

  final TextEditingController controller;
  final TargetPlatform platform;
  final KeyDataTransitMode? mode;
  final steps = <Map<String, Object?>>[];
  final _typed = <Map<String, Object?>>[];
  List<Map<String, Object?>>? _packets;

  bool recordTyped(KeyEvent event) {
    if (_packets != null) {
      _typed.add({
        'physical': event.physicalKey.usbHidUsage,
        'logical': event.logicalKey.keyId,
        'type': switch (event) {
          KeyDownEvent() => 'down',
          KeyUpEvent() => 'up',
          KeyRepeatEvent() => 'repeat',
          _ => throw StateError('Unexpected hardware key event type'),
        },
        'character': event.character,
        'synthesized': event.synthesized,
      });
    }
    return false;
  }

  Map<String, Object?> snapshot() {
    final value = controller.value;
    return {
      'text': value.text,
      'base': value.selection.baseOffset,
      'extent': value.selection.extentOffset,
      'affinity': value.selection.affinity.name,
    };
  }

  Future<void> send(
    WidgetTester tester,
    List<LogicalKeyboardKey> keys, {
    bool shift = false,
    bool wordModifier = false,
    bool lineModifier = false,
    bool shortcutModifier = false,
    required TargetPlatform targetPlatform,
  }) async {
    final before = snapshot();
    final packets = <Map<String, Object?>>[];
    _packets = packets;
    await sendKeys(
      tester,
      keys,
      shift: shift,
      wordModifier: wordModifier,
      lineModifier: lineModifier,
      shortcutModifier: shortcutModifier,
      targetPlatform: targetPlatform,
    );
    _packets = null;
    expect(packets, isNotEmpty);
    expect(_typed, isEmpty);
    steps.add({
      'keys': keys.map((key) => key.debugName).toList(),
      'before': before,
      'after': snapshot(),
      'packets': packets,
      'clipboard': (await Clipboard.getData(Clipboard.kTextPlain))?.text,
    });
  }

  void close() {
    HardwareKeyboard.instance.removeHandler(recordTyped);
    SystemChannels.keyEvent.setMessageHandler((Object? message) async {
      return ServicesBinding.instance.keyEventManager.handleRawKeyMessage(
        message! as Map<String, dynamic>,
      );
    });
    File('editor-raw-${platform.name}-${mode!.name}.json').writeAsStringSync(
      jsonEncode({
        'platform': platform.name,
        'mode': mode!.name,
        'steps': steps,
      }),
    );
  }
}
