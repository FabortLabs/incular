import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Root lookup diagnostics preserve their quoted ownership chain', (
    tester,
  ) async {
    await tester.pumpWidget(
      Builder(
        builder: (context) {
          for (final check in [debugCheckHasTable, debugCheckHasMediaQuery]) {
            try {
              check(context);
              fail('No ancestor should be available before the View.');
            } on FlutterError catch (error) {
              expect(
                error.toStringDeep(),
                contains(
                  '   The ownership chain for the affected widget is: "Builder ←\n     [root]"\n',
                ),
              );
            }
          }
          return View(view: tester.view, child: const SizedBox());
        },
      ),
      wrapWithView: false,
    );
  });

  testWidgets(
    'Table debug lookup recognizes self and traverses a lookup boundary',
    (tester) async {
      BuildContext? inside;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Table(
            children: [
              TableRow(
                children: [
                  LookupBoundary(
                    child: Builder(
                      builder: (context) {
                        inside = context;
                        return const SizedBox();
                      },
                    ),
                  ),
                ],
              ),
            ],
          ),
        ),
      );
      expect(debugCheckHasTable(tester.element(find.byType(Table))), isTrue);
      expect(debugCheckHasTable(inside!), isTrue);
    },
  );

  testWidgets(
    'MediaQuery debug lookup observes actual scopes without depending on them',
    (tester) async {
      var builds = 0;
      final child = Builder(
        builder: (context) {
          expect(debugCheckHasMediaQuery(context), isTrue);
          builds += 1;
          return View(view: tester.view, child: const SizedBox());
        },
      );
      const explicitScope = ValueKey('explicit MediaQuery');
      Widget root(double width) => MediaQuery(
        key: explicitScope,
        data: MediaQueryData(size: Size(width, 100)),
        child: child,
      );
      await tester.pumpWidget(root(100), wrapWithView: false);
      expect(
        debugCheckHasMediaQuery(tester.element(find.byKey(explicitScope))),
        isTrue,
      );
      expect(builds, 1);
      await tester.pumpWidget(root(200), wrapWithView: false);
      expect(builds, 1);
    },
  );
}
