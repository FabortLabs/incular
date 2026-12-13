import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (interactive, bindsPrimary) in [(false, false), (true, true)]) {
    testWidgets(
      'Raw scrollbar movement: interaction $interactive, matching scope $bindsPrimary',
      (tester) async {
        final primary = ScrollController();
        final other = ScrollController();
        addTearDown(primary.dispose);
        addTearDown(other.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MediaQuery(
              data: const MediaQueryData(),
              child: PrimaryScrollController(
                controller: primary,
                child: RawScrollbar(
                  interactive: interactive,
                  child: SingleChildScrollView(
                    controller: bindsPrimary ? null : other,
                    primary: bindsPrimary ? true : false,
                    child: const SizedBox(width: 100, height: 4000),
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(primary.hasClients, bindsPrimary);
        final pointer = await tester.startGesture(
          tester.getCenter(find.byType(SingleChildScrollView)),
        );
        await pointer.moveBy(const Offset(0, -20));
        expect(tester.takeException(), isNull);
        expect((bindsPrimary ? primary : other).offset, greaterThan(0));
        await pointer.up();
        await tester.pumpAndSettle();
      },
    );
  }
}
