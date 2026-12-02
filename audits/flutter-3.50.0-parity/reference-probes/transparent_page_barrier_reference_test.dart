import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'semantics_tester.dart';

void main() {
  testWidgets(
    'A transparent PageRouteBuilder barrier shields the exposed page',
    (WidgetTester tester) async {
      final semantics = SemanticsTester(tester);
      final home = GlobalKey();
      var taps = 0;
      await tester.pumpWidget(
        TestWidgetsApp(
          home: GestureDetector(
            key: home,
            behavior: HitTestBehavior.opaque,
            onTap: () => taps++,
            child: Semantics(
              label: 'lower page',
              child: const SizedBox.expand(),
            ),
          ),
        ),
      );
      const target = Offset(700, 500);
      await tester.tapAt(target);
      expect(taps, 1);
      expect(semantics, includesNodeWith(label: "lower page"));
      final NavigatorState navigator = Navigator.of(home.currentContext!);
      navigator.push(
        PageRouteBuilder<void>(
          transitionDuration: const Duration(milliseconds: 150),
          pageBuilder: (context, primary, secondary) => Semantics(
            label: 'upper page',
            child: const Align(
              alignment: Alignment.topLeft,
              child: SizedBox(width: 15, height: 15),
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
      expect(
        tester
            .widgetList<ModalBarrier>(find.byType(ModalBarrier))
            .map((barrier) => barrier.color),
        [null, null],
      );
      await tester.tapAt(target);
      expect(taps, 1);
      expect(navigator.canPop(), true);
      expect(semantics, includesNodeWith(label: "upper page"));
      expect(semantics, isNot(includesNodeWith(label: "lower page")));
      await tester.pumpAndSettle();
      expect(find.byType(ModalBarrier), findsOneWidget);
      semantics.dispose();
    },
  );
}
