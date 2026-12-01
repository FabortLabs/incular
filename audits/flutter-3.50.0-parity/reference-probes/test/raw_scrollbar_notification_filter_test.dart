import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'rejecting a scroll notification preserves the last painted thumb',
    (tester) async {
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      var accept = true;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: MediaQuery(
            data: const MediaQueryData(),
            child: RawScrollbar(
              thumbVisibility: true,
              controller: scroll,
              notificationPredicate: (event) => accept && event.depth == 0,
              child: SingleChildScrollView(
                controller: scroll,
                child: const SizedBox(width: 1000, height: 1000),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      void expectThumb(double y) {
        expect(
          find.byType(RawScrollbar),
          paints
            ..rect(rect: const Rect.fromLTRB(794, 0, 800, 600))
            ..rect(
              rect: Rect.fromLTWH(794, y, 6, 360),
              color: const Color(0x66BCBCBC),
            ),
        );
      }

      expectThumb(0);
      accept = false;
      scroll.jumpTo(50);
      await tester.pump();
      expect(scroll.offset, 50);
      expectThumb(0);
      accept = true;
      scroll.jumpTo(100);
      await tester.pump();
      expect(scroll.offset, 100);
      expectThumb(60);
    },
  );
}
