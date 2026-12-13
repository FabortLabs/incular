import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (axis, edge, page) in [
    (Axis.vertical, 90.0, 480.0),
    (Axis.horizontal, 160.0, 640.0),
  ]) {
    for (final (distance, expected) in [
      (edge - 0.01, 0.0),
      (edge, page),
      (edge + 0.01, page),
    ]) {
      testWidgets(
        'A $axis trailing thumb-edge touch at $distance scrolls to $expected',
        (tester) async {
          final controller = ScrollController();
          addTearDown(controller.dispose);
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: MediaQuery(
                data: const MediaQueryData(),
                child: ScrollConfiguration(
                  behavior: const ScrollBehavior().copyWith(scrollbars: false),
                  child: RawScrollbar(
                    controller: controller,
                    thumbVisibility: true,
                    child: SingleChildScrollView(
                      controller: controller,
                      scrollDirection: axis,
                      child: const SizedBox(width: 4000, height: 4000),
                    ),
                  ),
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();
          final vertical = axis == Axis.vertical;
          expect(
            find.byType(RawScrollbar),
            paints
              ..rect(
                rect: vertical
                    ? const Rect.fromLTRB(794, 0, 800, 600)
                    : const Rect.fromLTRB(0, 594, 800, 600),
              )
              ..rect(
                rect: vertical
                    ? const Rect.fromLTRB(794, 0, 800, 90)
                    : const Rect.fromLTRB(0, 594, 160, 600),
                color: const Color(0x66BCBCBC),
              ),
          );
          await tester.tapAt(
            vertical ? Offset(797, distance) : Offset(distance, 597),
          );
          await tester.pumpAndSettle();
          expect(controller.offset, expected);
        },
      );
    }
  }
}
