import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('Android texture resize returns acknowledged size instead of its requested size', () async {
    final TestDefaultBinaryMessenger messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    final List<MethodCall> calls = <MethodCall>[];
    messenger.setMockMethodCallHandler(SystemChannels.platform_views, (MethodCall call) async {
      calls.add(call);
      switch (call.method) {
        case 'create':
          return 1000 + ((call.arguments as Map<Object?, Object?>)['id']! as int);
        case 'resize':
          return <String, double>{'width': 499.5, 'height': 480.25};
        case 'dispose':
          return null;
      }
      throw StateError('unexpected method: ${call.method}');
    });
    addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform_views, null));

    final AndroidViewController first = PlatformViewsService.initAndroidView(
      id: 0,
      viewType: 'webview',
      layoutDirection: TextDirection.ltr,
    );
    final AndroidViewController second = PlatformViewsService.initAndroidView(
      id: 1,
      viewType: 'webview',
      layoutDirection: TextDirection.rtl,
    );
    await first.create(size: const Size(100, 100));
    await second.create(size: const Size(200, 300));
    expect(await second.setSize(const Size(500, 500)), const Size(499.5, 480.25));
    expect(calls.map((MethodCall call) => call.method), <String>['create', 'create', 'resize']);
    expect(calls.last.arguments, <String, Object>{'id': 1, 'width': 500.0, 'height': 500.0});
    expect(first.textureId, 1000);
    expect(second.textureId, 1001);
    await first.dispose();
    await second.dispose();
  });
}
