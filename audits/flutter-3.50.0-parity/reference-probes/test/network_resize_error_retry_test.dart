import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'failed actual resize key releases a shared retry without losing listeners',
    () async {
      final client = GatedHttpClient();
      final cache = PaintingBinding.instance.imageCache;
      debugNetworkImageHttpClientProvider = () => client;
      addTearDown(() {
        debugNetworkImageHttpClientProvider = null;
        cache.clear();
        cache.clearLiveImages();
      });
      ResizeImage provider() => const ResizeImage(
        NetworkImage('https://images.example.invalid/resize.png'),
        width: 5,
        height: 5,
      );
      final firstProvider = provider();
      final key = await firstProvider.obtainKey(ImageConfiguration.empty);
      expect(cache.statusForKey(key).untracked, isTrue);
      final first = firstProvider.resolve(ImageConfiguration.empty);
      final failure = Completer<Object>();
      final errorListener = ImageStreamListener(
        (_, _) => fail('404 produced an image'),
        onError: (error, _) => failure.complete(error as Object),
      );
      first.addListener(errorListener);
      addTearDown(() => first.removeListener(errorListener));
      expect(cache.statusForKey(key).pending, isTrue);
      await Future<void>.delayed(Duration.zero);
      expect(client.requests.length, 1);

      final missing = GatedResponse(404, const <int>[1, 2, 3, 4]);
      client.requests[0].gate.complete(missing);
      expect(await failure.future, isA<NetworkImageLoadException>());
      await Future<void>.delayed(Duration.zero);
      expect(missing.drained, isTrue);
      expect(cache.statusForKey(key).untracked, isTrue);

      final fresh = provider();
      expect(await fresh.obtainKey(ImageConfiguration.empty), key);
      final retry = fresh.resolve(ImageConfiguration.empty);
      final duplicate = provider().resolve(ImageConfiguration.empty);
      final frames = <Completer<ImageInfo>>[
        Completer<ImageInfo>(),
        Completer<ImageInfo>(),
      ];
      for (final (stream, frame) in [
        (retry, frames.first),
        (duplicate, frames.last),
      ]) {
        final listener = ImageStreamListener(
          (info, synchronous) {
            expect(synchronous, isFalse);
            frame.complete(info);
          },
          onError: (error, trace) =>
              frame.completeError(error as Object, trace),
        );
        stream.addListener(listener);
        addTearDown(() => stream.removeListener(listener));
      }
      expect(cache.statusForKey(key).pending, isTrue);
      await Future<void>.delayed(Duration.zero);
      expect(
        client.requests.length,
        2,
        reason: 'the two retry resolves share one request',
      );
      final png = base64Decode(
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAABmJLR0QA/wD/AP+gvaeTAAAACXBIWXMAAAsTAAALEwEAmpwYAAAAB3RJTUUH5gMQFwcdLl4wmwAAAAtJREFUCNdjYAACAAAFAAHiJgWbAAAAAElFTkSuQmCC',
      );
      client.requests[1].gate.complete(GatedResponse(200, png));
      final images = await Future.wait<ui.Image>(
        frames.map((frame) => frame.future.then((info) => info.image)),
      );
      expect(images.map((image) => (image.width, image.height)), [
        (1, 1),
        (1, 1),
      ]);
      expect(images.first.isCloneOf(images.last), isTrue);
      expect(cache.statusForKey(key).pending, isFalse);
      expect(cache.statusForKey(key).keepAlive, isTrue);
    },
  );
}

class GatedHttpClient extends Fake implements HttpClient {
  final requests = <GatedRequest>[];

  @override
  Future<HttpClientRequest> getUrl(Uri url) async {
    expect(url, Uri.parse('https://images.example.invalid/resize.png'));
    final request = GatedRequest();
    requests.add(request);
    return request;
  }
}

class GatedRequest extends Fake implements HttpClientRequest {
  final gate = Completer<HttpClientResponse>();

  @override
  Future<HttpClientResponse> close() => gate.future;
}

class GatedResponse extends Fake implements HttpClientResponse {
  GatedResponse(this.statusCode, this.bytes);
  final List<int> bytes;
  bool drained = false;

  @override
  final int statusCode;

  @override
  int get contentLength => bytes.length;

  @override
  HttpClientResponseCompressionState get compressionState =>
      HttpClientResponseCompressionState.notCompressed;

  @override
  StreamSubscription<List<int>> listen(
    void Function(List<int>)? onData, {
    Function? onError,
    void Function()? onDone,
    bool? cancelOnError,
  }) => Stream<List<int>>.value(bytes).listen(
    onData,
    onError: onError,
    onDone: onDone,
    cancelOnError: cancelOnError,
  );

  @override
  Future<E> drain<E>([E? futureValue]) async {
    drained = true;
    return futureValue ?? (futureValue as E);
  }
}
