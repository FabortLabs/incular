import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'An ellipsized inline child has no paint transform until it fits',
    (tester) async {
      final width = ValueNotifier<double>(100);
      addTearDown(width.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: ValueListenableBuilder<double>(
              valueListenable: width,
              builder: (_, width, child) =>
                  SizedBox(width: width, child: child),
              child: RichText(
                textDirection: TextDirection.ltr,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                text: const TextSpan(
                  style: TextStyle(fontFamily: 'Ahem', fontSize: 14),
                  children: [
                    WidgetSpan(child: SizedBox(width: 10, height: 12)),
                    WidgetSpan(child: SizedBox(width: 10, height: 12)),
                    TextSpan(text: 'XXXXXXXXXXXXXXXXXXXX'),
                    WidgetSpan(child: SizedBox(width: 20, height: 40)),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final paragraph = tester.renderObject<RenderParagraph>(
        find.byType(RichText),
      );
      final first = paragraph.firstChild!;
      final second = paragraph.childAfter(first)!;
      final inline = paragraph.childAfter(second)!;
      expect(first.localToGlobal(Offset.zero).dx, 0);
      expect(second.localToGlobal(Offset.zero).dx, 10);
      final direct = Matrix4.translationValues(10, 20, 0);
      paragraph.applyPaintTransform(inline, direct);
      expect(direct.storage, everyElement(0.0));
      expect(inline.getTransformTo(paragraph).storage, everyElement(0.0));
      final localBox = Offset.zero & inline.size;
      Rect paintBounds() =>
          MatrixUtils.transformRect(inline.getTransformTo(null), localBox);
      expect(paintBounds().isFinite, isFalse);
      final hidden = inline.localToGlobal(Offset.zero);
      expect(hidden.dx.isNaN && hidden.dy.isNaN, isTrue);

      width.value = 600;
      await tester.pump();
      expect(paragraph.childAfter(second), same(inline));
      final shown = inline.localToGlobal(Offset.zero);
      expect(shown.dx, closeTo(300, 0.002));
      expect(shown.dy.isFinite, isTrue);
      expect(paintBounds().topLeft, shown);
      expect(paintBounds().size, localBox.size);

      width.value = 100;
      await tester.pump();
      expect(paragraph.childAfter(second), same(inline));
      expect(inline.getTransformTo(paragraph).storage, everyElement(0.0));
      expect(paintBounds().isFinite, isFalse);
      expect(inline.size, localBox.size);
    },
  );
}
