import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _LocalRestorationManager extends TestRestorationManager {
  final Set<RestorationBucket> _dirty = <RestorationBucket>{};

  @override
  void initChannels() {}

  @override
  void scheduleSerializationFor(RestorationBucket bucket) {
    _dirty.add(bucket);
  }

  @override
  bool unscheduleSerializationFor(RestorationBucket bucket) => _dirty.remove(bucket);

  void serialize() {
    while (_dirty.isNotEmpty) {
      final RestorationBucket bucket = _dirty.first;
      _dirty.remove(bucket);
      bucket.finalize();
    }
  }
}

void main() {
  testWidgets('Moving a live root between ready buckets adopts its stored values', (
    WidgetTester tester,
  ) async {
    final firstManager = _LocalRestorationManager();
    final secondManager = _LocalRestorationManager();
    addTearDown(firstManager.dispose);
    addTearDown(secondManager.dispose);
    final firstData = <String, Object?>{};
    final secondData = <String, Object?>{};
    final first = RestorationBucket.root(manager: firstManager, rawData: firstData);
    final second = RestorationBucket.root(manager: secondManager, rawData: secondData);
    addTearDown(first.dispose);
    addTearDown(second.dispose);

    final rootKey = GlobalKey();
    RestorationBucket? observed;
    Widget build(RestorationBucket bucket) => UnmanagedRestorationScope(
      bucket: bucket,
      child: RootRestorationScope(
        key: rootKey,
        restorationId: 'screen',
        child: Builder(
          builder: (BuildContext context) {
            observed = RestorationScope.of(context);
            return const SizedBox.shrink();
          },
        ),
      ),
    );

    await tester.pumpWidget(build(first));
    final active = observed!;
    active.write<int>('count', 27);
    firstManager.serialize();
    expect((firstData['c'] as Map<Object?, Object?>).containsKey('screen'), isTrue);

    await tester.pumpWidget(build(second));
    firstManager.serialize();
    secondManager.serialize();
    expect(observed, same(active));
    expect(observed!.read<int>('count'), 27);
    expect(firstData, isEmpty);
    expect((secondData['c'] as Map<Object?, Object?>).containsKey('screen'), isTrue);
  });
}
