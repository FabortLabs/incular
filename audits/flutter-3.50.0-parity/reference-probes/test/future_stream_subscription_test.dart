import 'dart:async';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'asStream retains a completed value for its only subscription',
    () async {
      final result = Completer<String>();
      final stream = result.future.asStream();
      result.complete('hello');
      await result.future;
      expect(await stream.toList(), <String>['hello']);
      expect(() => stream.listen((_) {}), throwsStateError);
    },
  );

  test(
    'a canceled future stream subscription never receives the result',
    () async {
      final result = Completer<String>();
      final stream = result.future.asStream();
      final delivered = <String>[];
      final sub = stream.listen(delivered.add);
      await sub.cancel();
      result.complete('ignored');
      await result.future;
      expect(delivered, isEmpty);
      expect(() => stream.listen((_) {}), throwsStateError);
    },
  );

  test('a subscription keeps a temporary future stream alive', () async {
    final result = Completer<String>();
    final done = Completer<void>();
    final delivered = <String>[];
    final sub = result.future.asStream().listen(
      delivered.add,
      onDone: () {
        delivered.add('done');
        done.complete();
      },
    );
    result.complete('hello');
    await done.future;
    expect(delivered, <String>['hello', 'done']);
    await sub.cancel();
  });
}
