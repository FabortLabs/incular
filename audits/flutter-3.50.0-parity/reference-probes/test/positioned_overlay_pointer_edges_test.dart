import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Moved one-pixel overlay accepts top and left but not bottom or right', (
    WidgetTester tester,
  ) async {
    final controller = OverlayPortalController()..show();
    var hits = 0;
    var offset = 0.0;
    late StateSetter update;

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Overlay(
          initialEntries: <OverlayEntry>[
            OverlayEntry(
              builder: (BuildContext context) => StatefulBuilder(
                builder: (BuildContext context, StateSetter setState) {
                  update = setState;
                  return OverlayPortal(
                    controller: controller,
                    overlayChildBuilder: (BuildContext context) => Positioned(
                      left: offset,
                      top: offset,
                      width: 1,
                      height: 1,
                      child: GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onTap: () => hits += 1,
                      ),
                    ),
                    child: const SizedBox.shrink(),
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );

    await tester.tapAt(const Offset(0.5, 0.5));
    expect(hits, 1);
    update(() => offset = 50);
    await tester.pump();
    for (final point in <Offset>[
      const Offset(0.5, 0.5),
      const Offset(49.999, 50.5),
      const Offset(51, 50.5),
      const Offset(50.5, 51),
    ]) {
      await tester.tapAt(point);
      expect(hits, 1, reason: 'outside ${point.toString()}');
    }
    await tester.tapAt(const Offset(50.5, 50.5));
    expect(hits, 2);
    await tester.tapAt(const Offset(50, 50));
    expect(hits, 3);
  });
}
