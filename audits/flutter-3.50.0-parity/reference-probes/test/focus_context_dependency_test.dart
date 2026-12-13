import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Nearest Focus lookup subscribes only when requested', (WidgetTester tester) async {
    final scope = FocusScopeNode();
    final first = FocusNode();
    final second = FocusNode();
    addTearDown(scope.dispose);
    addTearDown(first.dispose);
    addTearDown(second.dispose);
    final seen = <bool>[];
    var reads = 0;

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: FocusScope(
          node: scope,
          child: Column(
            children: <Widget>[
              Builder(
                builder: (BuildContext context) {
                  expect(Focus.maybeOf(context, createDependency: false), isNull);
                  expect(
                    Focus.maybeOf(context, scopeOk: true, createDependency: false),
                    same(scope),
                  );
                  return const SizedBox.shrink();
                },
              ),
              Focus(
                focusNode: first,
                child: Column(
                  children: <Widget>[
                    Builder(
                      builder: (BuildContext context) {
                        expect(Focus.maybeOf(context), same(first));
                        seen.add(Focus.isAt(context));
                        return const SizedBox.square(dimension: 10);
                      },
                    ),
                    Builder(
                      builder: (BuildContext context) {
                        expect(Focus.maybeOf(context, createDependency: false), same(first));
                        reads += 1;
                        return const SizedBox.square(dimension: 10);
                      },
                    ),
                  ],
                ),
              ),
              Focus(focusNode: second, child: const SizedBox.square(dimension: 10)),
            ],
          ),
        ),
      ),
    );
    expect(seen, <bool>[false]);
    expect(reads, 1);
    first.requestFocus();
    await tester.pump();
    expect(first.hasPrimaryFocus, isTrue);
    expect(seen, <bool>[false]);
    await tester.pump();
    expect(seen, <bool>[false, true]);
    expect(reads, 1);
    second.requestFocus();
    await tester.pump();
    expect(second.hasPrimaryFocus, isTrue);
    expect(seen, <bool>[false, true]);
    await tester.pump();
    expect(seen, <bool>[false, true, false]);
    expect(reads, 1);
  });
}
