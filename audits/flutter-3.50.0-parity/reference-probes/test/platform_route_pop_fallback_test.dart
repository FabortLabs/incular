import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('the unhandled pop reply does not await the host', (tester) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    final hostResult = Completer<Object?>();
    final calls = <MethodCall>[];
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) {
      calls.add(call);
      return hostResult.future;
    });
    addTearDown(() {
      if (!hostResult.isCompleted) {
        hostResult.complete(null);
      }
      messenger.setMockMethodCallHandler(SystemChannels.platform, null);
    });

    const codec = JSONMethodCodec();
    final reply = await messenger.handlePlatformMessage(
      'flutter/navigation',
      codec.encodeMethodCall(const MethodCall('popRoute')),
      (_) {},
    );
    expect(codec.decodeEnvelope(reply!), isFalse);
    expect(hostResult.isCompleted, isFalse);
    expect(calls.single.method, 'SystemNavigator.pop');
    expect(calls.single.arguments, isNull);
    hostResult.complete(null);
    await tester.idle();
  });
}
