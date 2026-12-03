import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('already-created Android views send only changed layout directions', () async {
    final TestDefaultBinaryMessenger messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    final List<MethodCall> calls = <MethodCall>[];
    messenger.setMockMethodCallHandler(SystemChannels.platform_views, (MethodCall call) async {
      calls.add(call);
      if (call.method == 'create') {
        final Map<Object?, Object?> args = call.arguments as Map<Object?, Object?>;
        return args['hybrid'] == true ? null : 1000 + (args['id']! as int);
      }
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform_views, null));

    for (final bool hybrid in <bool>[false, true]) {
      final AndroidViewController view = hybrid
          ? PlatformViewsService.initExpensiveAndroidView(
              id: 7,
              viewType: 'webview',
              layoutDirection: TextDirection.ltr,
            )
          : PlatformViewsService.initAndroidView(
              id: 7,
              viewType: 'webview',
              layoutDirection: TextDirection.ltr,
            );
      final AndroidViewController other = PlatformViewsService.initAndroidView(
        id: 8,
        viewType: 'webview',
        layoutDirection: TextDirection.ltr,
      );
      await view.create(size: const Size(100, 100));
      await other.create(size: const Size(100, 100));
      calls.clear();
      await view.setLayoutDirection(TextDirection.rtl);
      await view.setLayoutDirection(TextDirection.rtl);
      await other.setLayoutDirection(TextDirection.ltr);
      await view.setLayoutDirection(TextDirection.ltr);
      expect(calls.map((MethodCall call) => call.method), <String>['setDirection', 'setDirection']);
      expect(calls.map((MethodCall call) => call.arguments), <Map<String, int>>[
        <String, int>{'id': 7, 'direction': 1},
        <String, int>{'id': 7, 'direction': 0},
      ]);
      await view.dispose();
      await other.dispose();
    }
  });
}
