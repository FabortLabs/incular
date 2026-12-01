import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('equal value keys share a cell, but different objects do not', (
    WidgetTester tester,
  ) async {
    late BuildContext context;
    final Object first = Object();
    final Object second = Object();
    var builds = 0;

    await tester.pumpWidget(
      SharedAppData(
        child: Builder(
          builder: (BuildContext ctx) {
            context = ctx;
            builds++;
            final int a = SharedAppData.getValue<Object, int>(
              ctx,
              first,
              () => 1,
            );
            final int b = SharedAppData.getValue<Object, int>(
              ctx,
              second,
              () => 2,
            );
            final int c = SharedAppData.getValue<Object, int>(
              ctx,
              const ValueKey<int>(42),
              () => 3,
            );
            return Text('$a/$b/$c', textDirection: TextDirection.ltr);
          },
        ),
      ),
    );

    expect(find.text('1/2/3'), findsOneWidget);
    SharedAppData.setValue<Object, int>(context, ValueKey<int>(42), 4);
    await tester.pump();
    expect(find.text('1/2/4'), findsOneWidget);
    expect(builds, 2);

    SharedAppData.setValue<Object, int>(context, first, 8);
    await tester.pump();
    expect(find.text('8/2/4'), findsOneWidget);
    expect(builds, 3);
  });

  testWidgets('null reruns the initializer but storing null twice is silent', (
    WidgetTester tester,
  ) async {
    late BuildContext context;
    var builds = 0;
    var initializers = 0;
    int? init() {
      initializers++;
      return null;
    }

    await tester.pumpWidget(
      SharedAppData(
        child: Builder(
          builder: (BuildContext ctx) {
            context = ctx;
            builds++;
            final int? once = SharedAppData.getValue<String, int?>(
              ctx,
              'nullable',
              init,
            );
            final int? twice = SharedAppData.getValue<String, int?>(
              ctx,
              'nullable',
              init,
            );
            return Text('$once/$twice', textDirection: TextDirection.ltr);
          },
        ),
      ),
    );

    expect(find.text('null/null'), findsOneWidget);
    expect(initializers, 2);
    expect(builds, 1);
    SharedAppData.setValue<String, int?>(context, 'nullable', 7);
    await tester.pump();
    expect(find.text('7/7'), findsOneWidget);
    expect(initializers, 2);
    expect(builds, 2);

    SharedAppData.setValue<String, int?>(context, 'nullable', null);
    await tester.pump();
    expect(find.text('null/null'), findsOneWidget);
    expect(initializers, 4);
    expect(builds, 3);
    SharedAppData.setValue<String, int?>(context, 'nullable', null);
    await tester.pump();
    expect(initializers, 4);
    expect(builds, 3);
  });
}
