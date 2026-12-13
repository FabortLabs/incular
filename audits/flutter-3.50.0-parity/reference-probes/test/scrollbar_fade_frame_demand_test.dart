import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('An opaque scrollbar needs no frames before the fade timer', (
    tester,
  ) async {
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
    final drag = await tester.startGesture(
      tester.getCenter(find.byType(SingleChildScrollView)),
    );
    await drag.moveBy(const Offset(0, -20));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    await drag.up();
    await tester.pump();
    expect(tester.binding.hasScheduledFrame, isFalse);
    await tester.pump(const Duration(milliseconds: 599));
    expect(tester.binding.hasScheduledFrame, isFalse);
    await tester.pump(const Duration(milliseconds: 1));
    expect(tester.binding.hasScheduledFrame, isTrue);
    await tester.pump(const Duration(milliseconds: 150));
    expect(
      find.byType(RawScrollbar),
      paints
        ..rect(rect: const Rect.fromLTRB(794, 0, 800, 600))
        ..rect(
          rect: const Rect.fromLTRB(794, 3, 800, 93),
          color: const Color(0x4FBCBCBC),
        ),
    );
    await tester.pump(const Duration(milliseconds: 150));
    expect(
      find.byType(RawScrollbar),
      isNot(paints..rect(rect: const Rect.fromLTRB(794, 3, 800, 93))),
    );
    // Flutter still requests a frame at the exact endpoint.
    expect(tester.binding.hasScheduledFrame, isTrue);
    await tester.pumpAndSettle(const Duration(milliseconds: 1));
    expect(tester.binding.hasScheduledFrame, isFalse);
  });
}
