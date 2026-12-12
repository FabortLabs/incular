import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final layout in [false, true]) {
    testWidgets(
      '${layout ? 'LayoutBuilder' : 'Builder'} reports and paints a recursive result',
      (tester) async {
        final shellKey = GlobalKey();
        final siblingKey = GlobalKey();
        var broken = true;
        late StateSetter setState;
        Widget build(BuildContext context) =>
            broken ? context.widget : const Text('Recovered');
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Column(
              key: shellKey,
              children: [
                SizedBox(
                  width: 300,
                  height: 100,
                  child: StatefulBuilder(
                    builder: (_, setter) {
                      setState = setter;
                      return layout
                          ? LayoutBuilder(
                              builder: (context, _) => build(context),
                            )
                          : Builder(builder: build);
                    },
                  ),
                ),
                Text('Healthy sibling', key: siblingKey),
              ],
            ),
          ),
        );
        final shell = shellKey.currentContext;
        final sibling = siblingKey.currentContext;
        final error = tester.takeException();
        expect(error, isFlutterError);
        expect(
          error.toString(),
          contains('A build function returned context.widget.'),
        );
        expect(find.byType(ErrorWidget), findsOneWidget);
        expect(find.text('Healthy sibling'), findsOneWidget);
        await tester.pump();
        expect(tester.takeException(), isNull);

        setState(() => broken = false);
        await tester.pump();
        expect(tester.takeException(), isNull);
        expect(find.byType(ErrorWidget), findsNothing);
        expect(find.text('Recovered'), findsOneWidget);
        expect(shellKey.currentContext, same(shell));
        expect(siblingKey.currentContext, same(sibling));
      },
    );
  }
}
