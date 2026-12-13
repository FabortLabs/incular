@TestOn('browser')
library;

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('compute yields and runs even when its result is discarded', () async {
    expect(kIsWeb, isTrue);
    var calls = 0;
    final pending = compute((int value) {
      calls++;
      return value * 2;
    }, 21);
    expect(calls, 0);
    expect(await pending, 42);
    expect(calls, 1);

    compute((int value) => calls += value, 1);
    expect(calls, 1);
    final error = StateError('callback error');
    await expectLater(compute((_) => throw error, null), throwsA(same(error)));
    expect(calls, 2);
  });
}
