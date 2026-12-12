import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'an empty undecorated editor paints only the caret when focused',
    (tester) async {
      final focus = FocusNode();
      final controller = TextEditingController();
      final captureKey = GlobalKey();
      EditableText.debugDeterministicCursor = true;
      addTearDown(() {
        EditableText.debugDeterministicCursor = false;
        controller.dispose();
        focus.dispose();
      });
      await tester.pumpWidget(
        TapRegionSurface(
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: RepaintBoundary(
                key: captureKey,
                child: SizedBox(
                  width: 96,
                  height: 64,
                  child: ColoredBox(
                    color: const Color(0xffffffff),
                    child: Stack(
                      children: [
                        Positioned(
                          left: 16,
                          top: 18,
                          width: 64,
                          height: 28,
                          child: EditableText(
                            controller: controller,
                            focusNode: focus,
                            style: const TextStyle(
                              fontSize: 14,
                              height: 1,
                              color: Color(0xff000000),
                            ),
                            cursorColor: const Color(0xffff0000),
                            backgroundCursorColor: const Color(0x00000000),
                            cursorWidth: 2,
                            cursorHeight: 12,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final root = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(captureKey),
      );
      Future<List<(int, int)>> ink() async => (await tester.runAsync(() async {
        final image = await root.toImage();
        final pixels = (await image.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        ))!;
        final red = <(int, int)>[];
        expect((image.width, image.height), (96, 64));
        for (var y = 0; y < 64; y++) {
          for (var x = 0; x < 96; x++) {
            final pixel = pixels.getUint32(4 * (y * 96 + x));
            if (pixel == 0xff0000ff) {
              red.add((x, y));
            } else {
              expect(pixel, 0xffffffff, reason: 'unexpected ink at ($x, $y)');
            }
          }
        }
        image.dispose();
        return red;
      }))!;

      expect(focus.hasFocus, isFalse);
      expect(await ink(), isEmpty);
      await tester.tapAt(
        tester.getCenter(find.byType(EditableText)),
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      expect(tester.testTextInput.hasAnyClients, isTrue);
      final caret = await ink();
      expect(caret, hasLength(24));
      expect(caret, [
        for (var y = 19; y < 31; y++) ...[(16, y), (17, y)],
      ]);
      await tester.tapAt(
        tester.getTopLeft(find.byKey(captureKey)) + const Offset(6, 6),
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump();
      expect(focus.hasFocus, isFalse);
      expect(tester.testTextInput.hasAnyClients, isFalse);
      expect(await ink(), isEmpty);
    },
  );
}
