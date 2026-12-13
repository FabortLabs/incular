import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('banner shadow is an independent rectangular mask', (
    tester,
  ) async {
    final original = debugDisableShadows;
    debugDisableShadows = false;
    addTearDown(() => debugDisableShadows = original);
    const rect = Rect.fromLTRB(-40, 28, 40, 40);
    const green = Color(0xff008000);
    const fill = Color(0xa0b71c1c);
    for (final color in <Color>[fill, const Color(0x00000000)]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Banner(
            message: 'Shadow banner',
            location: BannerLocation.topEnd,
            color: color,
            shadow: const BoxShadow(
              color: green,
              blurRadius: 8,
              offset: Offset(13, -7),
              spreadRadius: 22,
            ),
          ),
        ),
      );
      expect(
        find.byType(CustomPaint),
        paints
          ..rect(rect: rect, color: green, hasMaskFilter: true)
          ..rect(rect: rect, color: color, hasMaskFilter: false)
          ..paragraph(),
      );
    }
  });
}
