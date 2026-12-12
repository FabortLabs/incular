import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Decorate interior and nonbreaking spaces, not trailing breakable spaces',
    (tester) async {
      const color = Color(0xffff0000);
      const yellow = Color(0xffffff00);
      final key = GlobalKey();
      const style = TextStyle(
        fontFamily: 'Ahem',
        fontSize: 20,
        color: color,
        decoration: TextDecoration.underline,
        decorationStyle: TextDecorationStyle.double,
        decorationColor: yellow,
      );
      for (final (text, width, direction, softWrap, expected) in [
        ('AAA B', 70.0, TextDirection.ltr, true, (0, 60)),
        ('A A ', 120.0, TextDirection.ltr, false, (0, 60)),
        ('A A \nA', 120.0, TextDirection.ltr, true, (0, 60)),
        ('A A ', 120.0, TextDirection.rtl, false, (20, 80)),
        ('A A\u00a0', 120.0, TextDirection.ltr, false, (0, 80)),
        (' A ', 120.0, TextDirection.ltr, false, (0, 40)),
        ('   ', 120.0, TextDirection.ltr, false, null),
        ('A\u2003', 120.0, TextDirection.ltr, false, (0, 20)),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: direction,
            child: Align(
              alignment: Alignment.topLeft,
              child: RepaintBoundary(
                key: key,
                child: SizedBox(
                  width: width,
                  height: 60,
                  child: Align(
                    alignment: Alignment.topLeft,
                    child: Text(text, style: style, softWrap: softWrap),
                  ),
                ),
              ),
            ),
          ),
        );
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(key),
        );
        await tester.runAsync(() async {
          final image = await boundary.toImage();
          try {
            final bytes = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            final rows = <(int, int, int)>[];
            for (var y = 0; y < image.height; y++) {
              var left = image.width;
              var right = -1;
              for (var x = 0; x < image.width; x++) {
                final offset = (y * image.width + x) * 4;
                if (bytes.getUint8(offset + 1) > 0 &&
                    bytes.getUint8(offset + 3) > 0) {
                  left = x < left ? x : left;
                  right = x > right ? x : right;
                }
              }
              if (right >= 0) rows.add((y, left, right + 1));
            }
            (int, int)? extent;
            for (final (_, left, right) in rows) {
              final (oldLeft, oldRight) = extent ?? (left, right);
              extent = (
                left < oldLeft ? left : oldLeft,
                right > oldRight ? right : oldRight,
              );
            }
            expect(
              extent,
              expected,
              reason: '${text.runes.toList()}, $direction, wrap=$softWrap',
            );
          } finally {
            image.dispose();
          }
        });
      }
    },
  );
}
