import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('an empty raw viewport does not block the sibling behind it', (
    tester,
  ) async {
    for (final shrinkWrap in [false, true]) {
      var taps = 0;
      final key = GlobalKey();
      for (final pixels in [0.0, 900.0]) {
        final offset = ViewportOffset.fixed(pixels);
        final viewport = shrinkWrap
            ? ShrinkWrappingViewport(key: key, offset: offset)
            : Viewport(key: key, offset: offset);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Stack(
              fit: StackFit.expand,
              children: [
                GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () => taps++,
                ),
                viewport,
              ],
            ),
          ),
        );
        expect(tester.getSize(find.byKey(key)), const Size(800.0, 600.0));
        expect(offset.pixels, pixels);
        await tester.tapAt(const Offset(100.0, 100.0));
        expect(taps, pixels == 0.0 ? 1 : 2);
      }
    }
  });
}
