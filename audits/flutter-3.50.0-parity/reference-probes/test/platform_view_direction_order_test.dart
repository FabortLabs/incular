// Authored: verify the order and contents of real platform-view messages.
import 'dart:ui' show Size, TextDirection;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'pre-creation direction belongs to Create; a live change is sent once',
    () async {
      final calls = <MethodCall>[];
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
        call,
      ) async {
        calls.add(call);
        return call.method == 'create' ? 7 : null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(
          SystemChannels.platform_views,
          null,
        ),
      );
      final controller = PlatformViewsService.initAndroidView(
        id: 13,
        viewType: 'webview',
        layoutDirection: TextDirection.ltr,
      );
      addTearDown(controller.dispose);

      await controller.setLayoutDirection(TextDirection.rtl);
      await controller.setLayoutDirection(TextDirection.rtl);
      expect(calls, isEmpty);
      await controller.create(size: const Size(200, 100));
      expect(calls.map((call) => call.method), ['create']);
      expect(
        (calls.single.arguments as Map)['direction'],
        AndroidViewController.kAndroidLayoutDirectionRtl,
      );

      await controller.setLayoutDirection(TextDirection.ltr);
      await controller.setLayoutDirection(TextDirection.ltr);
      expect(calls.map((call) => call.method), ['create', 'setDirection']);
      expect(
        (calls.last.arguments as Map)['direction'],
        AndroidViewController.kAndroidLayoutDirectionLtr,
      );
    },
  );
}
