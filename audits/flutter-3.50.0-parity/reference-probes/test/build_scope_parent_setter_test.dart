import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('an ancestor setter runs its closure but cannot queue a build', (
    WidgetTester tester,
  ) async {
    var value = 0;
    var parentBuilds = 0;
    var deniedCallbacks = 0;
    var attempted = false;
    late StateSetter setter;

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: StatefulBuilder(
          builder: (context, setState) {
            setter = setState;
            parentBuilds++;
            return Column(
              children: [
                Text('value $value'),
                SizedBox(
                  height: 10,
                  child: Builder(
                    builder: (context) {
                      if (!attempted) {
                        attempted = true;
                        setter(() {
                          value = 1;
                          deniedCallbacks++;
                        });
                      }
                      return const SizedBox();
                    },
                  ),
                ),
              ],
            );
          },
        ),
      ),
    );
    final error = tester.takeException();
    expect(error, isFlutterError);
    expect(
      error.toString(),
      contains('setState() or markNeedsBuild() called during build'),
    );
    expect(deniedCallbacks, 1);
    expect(value, 1);
    expect(find.text('value 0'), findsOneWidget);
    await tester.pump();
    expect(parentBuilds, 1);
    expect(find.text('value 1'), findsNothing);

    setter(() => value = 2);
    await tester.pump();
    expect(parentBuilds, 2);
    expect(find.text('value 2'), findsOneWidget);
  });

  testWidgets('an active parent can invalidate an already mounted descendant', (
    WidgetTester tester,
  ) async {
    late StateSetter parentSetter;
    late StateSetter childSetter;
    var childWidth = 4.0;
    var updateChild = false;
    var childBuilds = 0;
    const key = Key('measured descendant');
    final retainedChild = StatefulBuilder(
      builder: (context, setter) {
        childSetter = setter;
        childBuilds++;
        return SizedBox(key: key, width: childWidth, height: 10);
      },
    );

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: StatefulBuilder(
            builder: (context, setter) {
              parentSetter = setter;
              if (updateChild) {
                childSetter(() => childWidth = 8);
              }
              return retainedChild;
            },
          ),
        ),
      ),
    );
    expect(tester.getSize(find.byKey(key)), const Size(4, 10));
    expect(childBuilds, 1);
    parentSetter(() => updateChild = true);
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(tester.getSize(find.byKey(key)), const Size(8, 10));
    expect(childBuilds, 2);
  });

  testWidgets('a sibling update does not invalidate a separate branch', (
    WidgetTester tester,
  ) async {
    late StateSetter siblingSetter;
    late StateSetter actorSetter;
    var attempt = false;
    var invoked = 0;
    var siblingBuilds = 0;
    Object? error;
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Column(
          children: [
            StatefulBuilder(
              builder: (context, setter) {
                siblingSetter = setter;
                siblingBuilds++;
                return Text('sibling $invoked');
              },
            ),
            StatefulBuilder(
              builder: (context, setter) {
                actorSetter = setter;
                if (attempt) {
                  try {
                    siblingSetter(() => invoked++);
                  } catch (caught) {
                    error = caught;
                  }
                }
                return const SizedBox.shrink();
              },
            ),
          ],
        ),
      ),
    );
    actorSetter(() => attempt = true);
    await tester.pump();
    expect(error, isFlutterError);
    expect(invoked, 1);
    expect(siblingBuilds, 1);
    expect(find.text('sibling 0'), findsOneWidget);
  });

  for (final constraintDependent in [false, true]) {
    final kind = constraintDependent ? 'LayoutBuilder' : 'Builder';
    testWidgets('$kind may update a retained descendant in the same frame', (
      WidgetTester tester,
    ) async {
      late StateSetter childSetter;
      var childWidth = 4.0;
      var updates = 0;
      const key = Key('stateless descendant');
      final child = StatefulBuilder(
        builder: (context, setter) {
          childSetter = setter;
          return SizedBox(key: key, width: childWidth, height: 10);
        },
      );
      Widget parent({required bool update}) {
        Widget build() {
          if (update && updates == 0) {
            childSetter(() {
              updates++;
              childWidth = 8;
            });
          }
          return child;
        }

        return Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: constraintDependent
                ? LayoutBuilder(builder: (context, constraints) => build())
                : Builder(builder: (context) => build()),
          ),
        );
      }

      await tester.pumpWidget(parent(update: false));
      expect(tester.getSize(find.byKey(key)), const Size(4, 10));
      await tester.pumpWidget(parent(update: true));
      expect(tester.takeException(), isNull);
      expect(updates, 1);
      expect(tester.getSize(find.byKey(key)), const Size(8, 10));
    });
  }
}
