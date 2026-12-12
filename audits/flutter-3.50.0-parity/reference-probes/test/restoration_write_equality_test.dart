// Authored probe: distinguish Dart value equality from owned compound values.
import 'dart:typed_data';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('restoration writes use Dart scalar and collection equality', (tester) async {
    final puts = <Map<Object?, Object?>>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.restoration,
      (call) async {
        if (call.method == 'get') {
          return {'enabled': true, 'data': null};
        }
        expect(call.method, 'put');
        puts.add(
          const StandardMessageCodec().decodeMessage(
                ByteData.sublistView(call.arguments as Uint8List),
              )
              as Map<Object?, Object?>,
        );
        return null;
      },
    );
    final manager = RestorationManager();
    addTearDown(manager.dispose);
    final root = (await manager.rootBucket)!;
    Future<void> flushAndIdle() async {
      manager.flushData();
      await tester.idle();
    }

    root.write('number', 1);
    await flushAndIdle();
    expect(puts, hasLength(1));
    root.write('number', 1.0);
    await flushAndIdle();
    expect(puts, hasLength(1));
    expect(root.read<Object>('number'), isA<int>());

    root.write('number', 9007199254740993);
    await flushAndIdle();
    expect(puts, hasLength(2));
    root.write('number', 9007199254740992.0);
    await flushAndIdle();
    // The VM compares the int operand as a double at this boundary.
    expect(puts, hasLength(2));
    expect(root.read<Object>('number'), 9007199254740993);
    expect(root.read<Object>('number'), isA<int>());

    root.remove<Object>('number');
    root.write('number', 9007199254740992.0);
    await flushAndIdle();
    expect(puts, hasLength(3));
    root.write('number', 9007199254740993);
    await flushAndIdle();
    expect(puts, hasLength(3));
    expect(root.read<Object>('number'), isA<double>());

    root.write('number', -0.0);
    await flushAndIdle();
    root.write('number', 0);
    await flushAndIdle();
    expect(puts, hasLength(4));
    expect(root.read<double>('number')!.isNegative, isTrue);

    root.write('number', double.nan);
    await flushAndIdle();
    root.write('number', double.nan);
    await flushAndIdle();
    expect(puts, hasLength(6));

    final first = <Object>[1];
    final second = <Object>[1];
    root.write('collection', first);
    await flushAndIdle();
    root.write('collection', first);
    await flushAndIdle();
    expect(puts, hasLength(7));
    root.write('collection', second);
    await flushAndIdle();
    expect(puts, hasLength(8));
    expect(root.read<Object>('collection'), same(second));

    root.write('collection', <String, int>{'a': 1});
    await flushAndIdle();
    root.write('collection', <String, int>{'a': 1});
    await flushAndIdle();
    expect(puts, hasLength(10));

    root.write('collection', Uint8List.fromList([22]));
    await flushAndIdle();
    root.write('collection', Uint8List.fromList([22]));
    await flushAndIdle();
    expect(puts, hasLength(12));
  });
}
