// A cached bundle shares one outstanding parse, not only completed data.
import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

class _Bundle extends CachingAssetBundle {
  int reads = 0;

  @override
  Future<ByteData> load(String key) async {
    expect(key, 'fixture');
    reads++;
    return ByteData(5);
  }
}

void main() {
  test(
    'Overlapping text and binary requests reuse the in-flight parse',
    () async {
      for (final binary in [false, true]) {
        final bundle = _Bundle();
        final started = Completer<void>();
        final finish = Completer<Object>();
        var parsers = 0;

        Future<Object> load(Future<Object> Function() parse) => binary
            ? bundle.loadStructuredBinaryData<Object>('fixture', (bytes) {
                expect(bytes.lengthInBytes, 5);
                return parse();
              })
            : bundle.loadStructuredData<Object>('fixture', (text) {
                expect(text.codeUnits, [0, 0, 0, 0, 0]);
                return parse();
              });

        final first = load(() {
          parsers++;
          started.complete();
          return finish.future;
        });
        await started.future;

        final second = load(() async {
          parsers++;
          return Object();
        });
        expect(second, same(first));
        expect(bundle.reads, 1);
        expect(parsers, 1);

        final value = Object();
        finish.complete(value);
        expect(await first, same(value));
        expect(await second, same(value));

        bundle.evict('fixture');
        final replacement = Object();
        expect(await load(() async => replacement), same(replacement));
        expect(bundle.reads, 2);
      }
    },
  );
}
