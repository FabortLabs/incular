import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class Registry implements SelectionRegistrar {
  final fragments = <Selectable>[];

  @override
  void add(Selectable selectable) => fragments.add(selectable);

  @override
  void remove(Selectable selectable) => fragments.remove(selectable);
}

void main() {
  testWidgets(
    'the two selected text fragments do not paint over a widget span',
    (tester) async {
      final registry = Registry();
      final capture = GlobalKey();
      final inline = GlobalKey();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: RepaintBoundary(
              key: capture,
              child: ColoredBox(
                color: const Color(0xffffffff),
                child: RichText(
                  selectionRegistrar: registry,
                  selectionColor: const Color(0xff117733),
                  text: TextSpan(
                    style: const TextStyle(
                      fontSize: 14,
                      color: Color(0x00000000),
                    ),
                    children: [
                      const TextSpan(text: 'before'),
                      WidgetSpan(
                        child: SizedBox(key: inline, width: 28, height: 14),
                      ),
                      const TextSpan(text: 'after'),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      expect(registry.fragments, hasLength(2));
      for (final fragment in registry.fragments) {
        fragment.dispatchSelectionEvent(const SelectAllSelectionEvent());
        expect(fragment.value.status, SelectionStatus.uncollapsed);
      }
      await tester.pump();

      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(capture),
      );
      final box = tester
          .getRect(find.byKey(inline))
          .shift(-tester.getTopLeft(find.byKey(capture)));
      await tester.runAsync(() async {
        final image = await boundary.toImage();
        try {
          final data = await image.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          );
          int pixel(int x, int y) => data!.getUint32(4 * (image.width * y + x));
          const selected = 0x117733ff;
          const blank = 0xffffffff;
          // Sample the interior of each range and the same scanline through the
          // middle of the box. Transparent glyphs keep the test about highlights.
          expect(
            pixel((box.left - 7).round(), box.center.dy.round()),
            selected,
          );
          expect(pixel(box.center.dx.round(), box.center.dy.round()), blank);
          expect(
            pixel((box.right + 7).round(), box.center.dy.round()),
            selected,
          );
        } finally {
          image.dispose();
        }
      });
    },
  );
}
