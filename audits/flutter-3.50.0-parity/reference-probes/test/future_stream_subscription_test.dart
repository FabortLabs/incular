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
}
