// Run alongside the unchanged SDK page_route_builder_test.dart and helper.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'button_tester.dart';
import 'page_route_builder_test.dart' show ModalPage, TestPage;

void main() {
  testWidgets(
    'The original PageRouteBuilder barrier leaves both tap regions blocked',
    (WidgetTester tester) async {
      await tester.pumpWidget(const TestPage());
      final button = find.byType(TestButton);
      final coveredButton = tester.getCenter(button);
      await tester.tap(button);
      await tester.pumpAndSettle();
      final modal = find.byType(ModalPage);
      expect(modal, findsOneWidget);
      final route = ModalRoute.of(tester.element(modal))!;
      expect(route.opaque, isFalse);
      expect(route.barrierDismissible, isFalse);
      expect(route.barrierColor, const Color(0x8A000000));
      for (final position in [const Offset(12, 12), coveredButton]) {
        await tester.tapAt(position);
        await tester.pumpAndSettle();
        expect(modal, findsOneWidget);
        expect(ModalRoute.of(tester.element(modal)), same(route));
        expect(route.isCurrent, isTrue);
      }
      route.navigator!.pop();
      await tester.pumpAndSettle();
      expect(modal, findsNothing);
      expect(button, findsOneWidget);
    },
  );
}
