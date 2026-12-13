import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('missing system menu produces an error envelope without throwing from delivery', () async {
    ServicesBinding.systemContextMenuClient = null;
    const JSONMethodCodec codec = JSONMethodCodec();
    final ByteData bytes = codec.encodeMethodCall(
      const MethodCall('ContextMenu.onPerformCustomAction', <dynamic>[
        0,
        'test-id',
      ]),
    );
    final Completer<ByteData?> reply = Completer<ByteData?>();
    await TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .handlePlatformMessage('flutter/platform', bytes, reply.complete);
    final ByteData? envelope = await reply.future;
    expect(envelope, isNotNull);
    expect(
      () => codec.decodeEnvelope(envelope!),
      throwsA(
        isA<PlatformException>()
            .having((PlatformException e) => e.code, 'code', 'error')
            .having((PlatformException e) => e.details, 'details', isNull)
            .having(
              (PlatformException e) => e.message,
              'message',
              contains('no SystemContextMenuClient'),
            ),
      ),
    );
  });
}
