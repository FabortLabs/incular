import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('only actual, non-visible paragraph overflow clips inline paint', (
    tester,
  ) async {
    final key = GlobalKey();
    const inlineColor = Color(0xff26835f);

    Future<RenderParagraph> paragraph(
      double height,
      TextOverflow overflow,
    ) async {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              height: height,
              child: RichText(
                key: key,
                overflow: overflow,
                text: const TextSpan(
                  style: TextStyle(fontSize: 14),
                  children: [
                    TextSpan(text: 'A'),
                    WidgetSpan(
                      child: ColoredBox(
                        color: inlineColor,
                        child: SizedBox(width: 20, height: 20),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      return tester.renderObject<RenderParagraph>(find.byKey(key));
    }

    RenderParagraph? retained;
    for (final (height, overflow, shouldClip) in [
      (40.0, TextOverflow.clip, false),
      (8.0, TextOverflow.clip, true),
      (8.0, TextOverflow.ellipsis, true),
      (8.0, TextOverflow.visible, false),
      (40.0, TextOverflow.clip, false),
    ]) {
      final render = await paragraph(height, overflow);
      retained ??= render;
      expect(render, same(retained));
      final inlineDraw = paints..rect(color: inlineColor);
      expect(render, inlineDraw);
      final clip = paints..clipRect(rect: Offset.zero & render.size);
      expect(render, shouldClip ? clip : isNot(clip));
      if (shouldClip) {
        expect(render, paints
          ..clipRect(rect: Offset.zero & render.size)
          ..rect(color: inlineColor));
      }
    }
  });
}
