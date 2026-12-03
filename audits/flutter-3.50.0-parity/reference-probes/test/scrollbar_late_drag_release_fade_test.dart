import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (mouseX, hoverBeforeRelease) in <(double?, bool)>[
    (null, false),
    (790, false),
    (795, true),
    (795, false),
  ]) {
    testWidgets(
      'Delayed scrollbar frame (mouse x: $mouseX; before release: $hoverBeforeRelease)',
      (tester) async {
        await tester.pumpWidget(
          const Directionality(
            textDirection: TextDirection.ltr,
            child: MediaQuery(
              data: MediaQueryData(),
              child: RawScrollbar(
                child: SingleChildScrollView(
                  child: SizedBox(width: 4000, height: 4000),
                ),
              ),
            ),
          ),
        );
        final thumb = find.byType(RawScrollbar);
        final drag = await tester.startGesture(
          tester.getCenter(find.byType(SingleChildScrollView)),
        );
        await drag.moveBy(const Offset(0, -20));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 500));

        void expectAlpha(Color color) {
          expect(
            thumb,
            paints
              ..rect(rect: const Rect.fromLTRB(794, 0, 800, 600))
              ..rect(rect: const Rect.fromLTRB(794, 3, 800, 93), color: color),
          );
        }

        const full = Color(0x66BCBCBC);
        expectAlpha(full);
        Future<void> hover() async {
          if (mouseX == null) return;
          final mouse = await tester.createGesture(
            kind: PointerDeviceKind.mouse,
          );
          await mouse.addPointer(location: const Offset(750, 5));
          addTearDown(mouse.removePointer);
          await mouse.moveTo(Offset(mouseX, 5));
        }

        if (hoverBeforeRelease) await hover();
        await drag.up();
        if (!hoverBeforeRelease) await hover();
        final staysVisible = mouseX == 795 && !hoverBeforeRelease;
        // No intermediate frame at the timer deadline.
        await tester.pump(const Duration(seconds: 3));
        expectAlpha(full);
        await tester.pump(const Duration(milliseconds: 150));
        expectAlpha(staysVisible ? full : const Color(0x4FBCBCBC));
        await tester.pump(const Duration(milliseconds: 150));
        if (staysVisible) {
          expectAlpha(full);
        } else {
          expect(
            thumb,
            isNot(paints..rect(rect: const Rect.fromLTRB(794, 3, 800, 93))),
          );
        }
      },
    );
  }
}
