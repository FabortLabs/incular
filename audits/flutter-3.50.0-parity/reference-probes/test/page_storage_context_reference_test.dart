import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('PageStorage stops at its closest scope and includes its key', (
    tester,
  ) async {
    final bucket = PageStorageBucket();
    Future<void> mount({
      required String outer,
      required String scope,
      required bool write,
      required int? expected,
    }) async {
      await tester.pumpWidget(
        TestWidgetsApp(
          home: KeyedSubtree(
            key: PageStorageKey(outer),
            child: PageStorage(
              key: PageStorageKey(scope),
              bucket: bucket,
              child: Builder(
                key: const PageStorageKey(123),
                builder: (context) {
                  final current = PageStorage.of(context);
                  if (write) {
                    current.writeState(context, 7);
                    current.writeState(context, 8, identifier: 123);
                  }
                  expect(current.readState(context), expected);
                  expect(current.readState(context, identifier: 123), 8);
                  return const SizedBox.shrink();
                },
              ),
            ),
          ),
        ),
      );
    }

    await mount(outer: 'a', scope: 'scope', write: true, expected: 7);
    await mount(outer: 'b', scope: 'scope', write: false, expected: 7);
    await mount(outer: 'b', scope: 'other', write: false, expected: null);
  });

  testWidgets('each push has its own mounted PageStorage bucket', (
    tester,
  ) async {
    final navigator = GlobalKey<NavigatorState>();
    final fresh = <PageStorageBucket>[];
    await tester.pumpWidget(
      TestWidgetsApp(
        navigatorKey: navigator,
        home: Builder(
          builder: (context) {
            PageStorage.of(context)
                .writeState(context, 'home', identifier: 'file');
            return const SizedBox.shrink();
          },
        ),
        routes: {
          '/file': (_) => Builder(
            builder: (context) {
              final bucket = PageStorage.of(context);
              final old = bucket.readState(context, identifier: 'file');
              if (old == null) {
                fresh.add(bucket);
                bucket.writeState(context, 'file', identifier: 'file');
              } else {
                expect(old, 'file');
              }
              return const SizedBox.shrink();
            },
          ),
        },
      ),
    );
    final state = navigator.currentState!;
    for (final push in [true, true, false, false, true]) {
      if (push) {
        state.pushNamed<void>('/file');
      } else {
        state.pop();
      }
      await tester.pumpAndSettle();
    }
    expect(fresh, hasLength(3));
    expect(fresh.toSet(), hasLength(3));
  });
}
