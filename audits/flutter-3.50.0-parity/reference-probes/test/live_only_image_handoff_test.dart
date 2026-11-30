import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Provider extends ImageProvider<_Provider> {
  _Provider(this.images);

  final List<ui.Image> images;
  final List<Completer<ImageInfo>> pending = [];

  int get loads => pending.length;

  @override
  Future<_Provider> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture<_Provider>(this);

  @override
  ImageStreamCompleter loadImage(_Provider key, ImageDecoderCallback decode) {
    final completion = Completer<ImageInfo>();
    pending.add(completion);
    return OneFrameImageStreamCompleter(completion.future);
  }

  void complete(int index) {
    pending[index].complete(ImageInfo(image: images[index].clone()));
  }
}

void main() {
  testWidgets('Only a same-frame replacement inherits a live-only image', (
    WidgetTester tester,
  ) async {
    final cache = PaintingBinding.instance.imageCache;
    final limit = cache.maximumSize;
    cache.maximumSize = 0;
    addTearDown(() {
      cache.maximumSize = limit;
      cache.clear();
      cache.clearLiveImages();
    });
    final images = (await tester.runAsync(
      () async => [
        await createTestImage(width: 8, height: 8, cache: false),
        await createTestImage(width: 9, height: 9, cache: false),
      ],
    ))!;
    addTearDown(() {
      for (final image in images) {
        image.dispose();
      }
    });
    final provider = _Provider(images);

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Column(
          children: [
            Image(image: provider),
            Image(image: provider),
          ],
        ),
      ),
    );
    expect(provider.loads, 1);
    expect(cache.statusForKey(provider).live, isTrue);
    expect(cache.currentSize, 0);
    provider.complete(0);
    await tester.idle();
    await tester.pump();

    await tester.pumpWidget(Image(image: provider));
    expect(provider.loads, 1);
    expect(tester.widget<RawImage>(find.byType(RawImage)).image!.width, 8);
    expect(cache.statusForKey(provider).live, isTrue);

    await tester.pumpWidget(const SizedBox());
    expect(cache.statusForKey(provider).untracked, isTrue);
    expect(cache.currentSize, 0);

    await tester.pumpWidget(Image(image: provider));
    expect(provider.loads, 2);
    provider.complete(1);
    await tester.idle();
    await tester.pump();
    expect(tester.widget<RawImage>(find.byType(RawImage)).image!.width, 9);
  });
}
