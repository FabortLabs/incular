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
}
