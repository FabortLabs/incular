import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

class _Wire extends BinaryMessenger {
  _Wire(this.response);

  final int response;
  final List<String> sentChannels = <String>[];
  final Map<String, MessageHandler> handlers = <String, MessageHandler>{};

  @override
  Future<ByteData?> send(String channel, ByteData? message) async {
    final MethodCall call = const JSONMethodCodec().decodeMethodCall(message);
    expect(call.method, 'sayHello');
    expect(call.arguments, 'hello');
    sentChannels.add(channel);
    return const JSONMethodCodec().encodeSuccessEnvelope(response);
  }

  @override
  void setMessageHandler(String channel, MessageHandler? handler) {
    if (handler == null) {
      handlers.remove(channel);
    } else {
      handlers[channel] = handler;
    }
  }

  @override
  Future<void> handlePlatformMessage(
    String channel,
    ByteData? data,
    ui.PlatformMessageResponseCallback? callback,
  ) async {
    callback?.call(await handlers[channel]?.call(data));
  }
}

void main() {
  test(
    'explicit method messengers work and stay isolated without a binding',
    () async {
      const JSONMethodCodec codec = JSONMethodCodec();
      final _Wire first = _Wire(11);
      final _Wire second = _Wire(22);
      final MethodChannel a = MethodChannel('mock', codec, first);
      final MethodChannel b = MethodChannel('mock', codec, second);

      expect(a.binaryMessenger, same(first));
      expect(b.binaryMessenger, same(second));
      expect(await a.invokeMethod<int>('sayHello', 'hello'), 11);
      expect(second.sentChannels, isEmpty);
      expect(await b.invokeMethod<int>('sayHello', 'hello'), 22);
      expect(first.sentChannels, <String>['mock']);
      expect(second.sentChannels, <String>['mock']);

      a.setMethodCallHandler((MethodCall call) async => 8);
      b.setMethodCallHandler((MethodCall call) async {
        expect(call.method, 'probe');
        expect(call.arguments, 5);
        return 13;
      });
      a.setMethodCallHandler(null);
      expect(first.handlers, isEmpty);
      final ByteData request = codec.encodeMethodCall(
        const MethodCall('probe', 5),
      );
      final ByteData? reply = await second.handlers['mock']!(request);
      expect(reply, isNotNull);
      expect(codec.decodeEnvelope(reply!), 13);
    },
  );
}
