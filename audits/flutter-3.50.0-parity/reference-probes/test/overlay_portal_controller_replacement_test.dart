import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Replacing a controller retains the visible child and its order', (
    WidgetTester tester,
  ) async {
    final original = OverlayPortalController()..show();
    final sibling = OverlayPortalController()..show();
    final replacement = OverlayPortalController();
    OverlayPortalController current = original;
    late StateSetter update;
    final taps = <String>[];
    const popup = ValueKey<String>('changed popup');

    Widget portal(OverlayPortalController controller, String label, Key key) {
      return OverlayPortal(
        controller: controller,
        overlayChildBuilder: (BuildContext context) => Positioned(
          left: 25,
          top: 25,
          width: 40,
          height: 30,
          child: GestureDetector(
            key: key,
            behavior: HitTestBehavior.opaque,
            onTap: () => taps.add(label),
          ),
        ),
        child: const SizedBox.square(dimension: 10),
      );
    }

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Overlay(
          initialEntries: <OverlayEntry>[
            OverlayEntry(
              builder: (BuildContext context) => StatefulBuilder(
                builder: (BuildContext context, StateSetter setState) {
                  update = setState;
                  return Stack(
                    children: <Widget>[
                      portal(current, 'changed', popup),
                      portal(sibling, 'sibling', const ValueKey<String>('sibling popup')),
                    ],
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );
    final Element retained = tester.element(find.byKey(popup));
    Future<void> hit(String expected) async {
      await tester.tapAt(const Offset(33, 33));
      expect(taps.removeLast(), expected);
    }

    await hit('sibling');
    update(() => current = replacement);
    await tester.pump();
    expect(tester.element(find.byKey(popup)), same(retained));
    expect(original.isShowing, isFalse);
    expect(replacement.isShowing, isTrue);
    original.show();
    await tester.pump();
    await hit('sibling');

    // The pending show on original is now older than the mounted portal's
    // order and must not undo it when original takes over.
    sibling.show();
    replacement.show();
    await tester.pump();
    await hit('changed');
    update(() => current = original);
    await tester.pump();
    expect(tester.element(find.byKey(popup)), same(retained));
    expect(replacement.isShowing, isFalse);
    expect(original.isShowing, isTrue);
    await hit('changed');

    // A newer detached show exposes a cached-location assertion in this
    // pinned Flutter revision. Incular keeps the popup and raises it.
    sibling.show();
    await tester.pump();
    await hit('sibling');
    replacement.show();
    update(() => current = replacement);
    await tester.pump();
    expect(
      tester.takeException().toString(),
      contains('cachedLocation._zOrderIndex == zOrderIndex'),
    );
  });
}
