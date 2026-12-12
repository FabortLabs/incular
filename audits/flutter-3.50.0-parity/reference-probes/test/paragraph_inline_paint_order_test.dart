import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const marker = Color(0xffb93851);

void main() {
  testWidgets('overlapping inline content paints after the shaped glyphs', (
    tester,
  ) async {
    final paragraph = GlobalKey();
    final inline = GlobalKey();
    for (final overflow in [TextOverflow.clip, TextOverflow.fade]) {
      await tester.pumpWidget(
        Align(
          alignment: Alignment.topLeft,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 100),
            child: RichText(
              key: paragraph,
              textDirection: TextDirection.ltr,
              maxLines: 3,
              overflow: overflow,
              text: TextSpan(
                style: const TextStyle(fontFamily: 'Ahem', fontSize: 14),
                children: [
                  const TextSpan(text: 'A'),
                  WidgetSpan(
                    alignment: PlaceholderAlignment.top,
                    child: CustomPaint(
                      key: inline,
                      size: const Size(10, 14),
                      painter: const _Overlap(),
                    ),
                  ),
                  const TextSpan(text: '\nB\nC\nD'),
                ],
              ),
            ),
          ),
        ),
      );
      expect(
        tester.getTopLeft(find.byKey(inline)).dx,
        closeTo(tester.getTopLeft(find.byKey(paragraph)).dx + 14, 0.001),
      );
      final render = tester.renderObject<RenderParagraph>(
        find.byKey(paragraph),
      );
      expect(
        render,
        paints
          ..paragraph()
          ..rect(color: marker),
      );
    }
  });
}

class _Overlap extends CustomPainter {
  const _Overlap();

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(
      const Rect.fromLTWH(-14, 0, 24, 14),
      Paint()..color = marker,
    );
  }

  @override
  bool shouldRepaint(covariant _Overlap oldDelegate) => false;
}
