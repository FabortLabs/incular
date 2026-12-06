import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final useGlobal in [false, true]) {
    testWidgets('Text and RichText switch inline lifetime, global=$useGlobal', (
      tester,
    ) async {
      final Key childKey = useGlobal ? GlobalKey() : const ValueKey('local');
      Element? previousInline;
      RenderObject? previousRender;
      Rect? previousRect;
      for (final (explicit, height, switches) in [
        (false, 20.0, false),
        (false, 24.0, false),
        (true, 24.0, true),
        (true, 20.0, false),
        (false, 20.0, true),
      ]) {
        final span = TextSpan(
          children: [
            WidgetSpan(
              child: SizedBox(key: childKey, width: 40, height: height),
            ),
          ],
        );
        final paragraph = explicit
            ? RichText(text: span, textDirection: TextDirection.ltr)
            : Text.rich(span, textDirection: TextDirection.ltr);
        await tester.pumpWidget(Center(child: paragraph));
        final finder = find.byKey(childKey);
        final inline = tester.element(finder);
        final render = tester.renderObject(find.byType(RichText));
        final rect = tester.getRect(finder);
        expect(rect.size, Size(40, height));
        if (previousInline != null) {
          expect(identical(previousInline, inline), !switches || useGlobal);
          expect(identical(previousRender, render), !switches);
          if (switches) {
            expect(rect, previousRect);
          }
        }
        previousInline = inline;
        previousRender = render;
        previousRect = rect;
      }
    });
  }
}
