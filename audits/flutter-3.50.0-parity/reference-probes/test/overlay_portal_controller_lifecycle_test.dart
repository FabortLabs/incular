// Authored probe; this is not counted as an upstream test registration.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('removed portal drops visibility and detached show queues for a new portal', (
    WidgetTester tester,
  ) async {
    final controller = OverlayPortalController();
    const popupKey = ValueKey<String>('popup');
    Widget newOverlay() {
      return Directionality(
        textDirection: TextDirection.ltr,
        child: Overlay(
          initialEntries: <OverlayEntry>[
            OverlayEntry(
              builder: (BuildContext _) => OverlayPortal(
                controller: controller,
                overlayChildBuilder: (BuildContext _) =>
                    const SizedBox(width: 20, height: 20, key: popupKey),
                child: const SizedBox(width: 10, height: 10),
              ),
            ),
          ],
        ),
      );
    }

    controller.show();
    await tester.pumpWidget(newOverlay());
    expect(find.byKey(popupKey), findsOneWidget);
    expect(controller.isShowing, isTrue);

    await tester.pumpWidget(const SizedBox.shrink());
    expect(find.byKey(popupKey), findsNothing);
    expect(controller.isShowing, isFalse);

    await tester.pumpWidget(newOverlay());
    expect(find.byKey(popupKey), findsNothing);
    expect(controller.isShowing, isFalse);
    await tester.pumpWidget(const SizedBox.shrink());

    controller.show();
    await tester.pumpWidget(newOverlay());
    expect(find.byKey(popupKey), findsOneWidget);
    expect(controller.isShowing, isTrue);
    expect(tester.takeException(), isNull);
  });
}
