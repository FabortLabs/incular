import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'a direct empty file load evicts the old key before reporting',
    () async {
      final root = await Directory.systemTemp.createTemp('direct-file-image-');
      addTearDown(() => root.delete(recursive: true));
      final file = File('${root.path}/image.png');
      final oldReporter = FlutterError.onError;
      addTearDown(() => FlutterError.onError = oldReporter);
      final binding = PaintingBinding.instance;
      final provider = FileImage(file, scale: 2);
      addTearDown(() => binding.imageCache.evict(provider));

      await file.writeAsBytes(
        base64Decode(
          'iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAYAAADED76LAAAAEklEQVR42mOQiTv4Hx9mGBkKAB3PjoF7MRzrAAAAAElFTkSuQmCC',
        ),
      );
      final firstFrame = Completer<ImageInfo>();
      final source = provider.resolve(ImageConfiguration.empty);
      final listener = ImageStreamListener(
        (info, _) => firstFrame.complete(info),
      );
      source.addListener(listener);
      final info = await firstFrame.future;
      source.removeListener(listener);
      addTearDown(info.dispose);
      expect(binding.imageCache.statusForKey(provider).keepAlive, isTrue);
      expect(info.image.width, 8);
      expect(info.scale, 2);

      await file.writeAsBytes(<int>[]);
      final reported = Completer<(Object, ImageCacheStatus)>();
      FlutterError.onError = (details) => reported.complete((
        details.exception,
        binding.imageCache.statusForKey(provider),
      ));
      var decodes = 0;
      final completer = provider.loadBuffer(provider, (
        ui.ImmutableBuffer buffer, {
        int? cacheWidth,
        int? cacheHeight,
        bool allowUpscaling = true,
      }) {
        decodes++;
        return binding.instantiateImageCodecWithSize(buffer);
      });
      expect(completer.debugLabel, file.path);
      expect(binding.imageCache.statusForKey(provider).keepAlive, isTrue);
      final (error, status) = await reported.future;
      expect(error, isStateError);
      expect(status.untracked, isTrue);
      expect(decodes, 0);
      expect(info.image.width, 8);
    },
  );
}
