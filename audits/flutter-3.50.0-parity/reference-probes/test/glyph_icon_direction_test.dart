import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Icon mirroring follows the resolved direction without changing its size', (
    WidgetTester tester,
  ) async {
    for (final (ambient, override, directional, mirrored) in <
      (TextDirection, TextDirection?, bool, bool)
    >[
      (TextDirection.ltr, null, true, false),
      (TextDirection.rtl, null, true, true),
      (TextDirection.rtl, TextDirection.ltr, true, false),
      (TextDirection.ltr, TextDirection.rtl, true, true),
      (TextDirection.rtl, null, false, false),
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: ambient,
          child: Center(
            child: Icon(
              directional
                  ? const IconData(0x46, matchTextDirection: true)
                  : const IconData(0x46),
              textDirection: override,
            ),
          ),
        ),
      );
      final icon = find.byType(Icon);
      final descendant = find.descendant(of: icon, matching: find.byType(Transform));
      expect(tester.getSize(icon), const Size.square(24));
      expect(tester.widget<RichText>(find.byType(RichText)).textDirection, override ?? ambient);
      if (mirrored) {
        final transform = tester.widget<Transform>(descendant);
        expect(transform.transform.entry(0, 0), -1);
        expect(transform.transform.entry(1, 1), 1);
        expect(transform.alignment, Alignment.center);
        expect(transform.transformHitTests, isFalse);
      } else {
        expect(descendant, findsNothing);
      }
    }
  });

  testWidgets('Icon requires a direction even when the glyph data is absent', (
    WidgetTester tester,
  ) async {
    await tester.pumpWidget(const Center(child: Icon(null)));
    expect(tester.takeException(), isFlutterError);
    await tester.pumpWidget(
      const Center(child: Icon(null, textDirection: TextDirection.ltr)),
    );
    expect(tester.takeException(), isNull);
    expect(tester.getSize(find.byType(Icon)), const Size.square(24));
  });
}
