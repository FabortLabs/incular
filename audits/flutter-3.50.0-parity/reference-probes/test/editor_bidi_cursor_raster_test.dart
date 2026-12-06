import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Only the current two bidi cursor columns are painted', (
    tester,
  ) async {
    final bool previous = EditableText.debugDeterministicCursor;
    EditableText.debugDeterministicCursor = true;
    addTearDown(() => EditableText.debugDeterministicCursor = previous);
    for (final (
          TextDirection direction,
          String text,
          int downstream,
          int upstream,
        )
        in [
          (TextDirection.ltr, 'ABCאבג', 84, 40),
          (TextDirection.rtl, 'אבגABC', 31, 75),
        ]) {
      final controller = TextEditingController(text: text);
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      final boundary = GlobalKey();
      await tester.pumpWidget(
        Directionality(
          textDirection: direction,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 120,
              height: 20,
              child: RepaintBoundary(
                key: boundary,
                child: Padding(
                  padding: const EdgeInsets.only(top: 2),
                  child: EditableText(
                    focusNode: focus,
                    controller: controller,
                    cursorColor: const Color(0xffff0000),
                    backgroundCursorColor: const Color(0xff666666),
                    style: const TextStyle(
                      fontSize: 14,
                      color: Color(0x00000000),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      focus.requestFocus();
      await tester.pump();
      final render = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundary),
      );
      for (final (TextAffinity affinity, int expectedX) in [
        (TextAffinity.downstream, downstream),
        (TextAffinity.upstream, upstream),
        (TextAffinity.downstream, downstream),
      ]) {
        controller.selection = TextSelection.collapsed(
          offset: text.length,
          affinity: affinity,
        );
        await tester.pump();
        expect(focus.hasPrimaryFocus, isTrue);
        final rgba = (await tester.runAsync(() async {
          final image = await render.toImage();
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          image.dispose();
          return data.buffer.asUint8List();
        }))!;
        expect(rgba.length, 120 * 20 * 4);
        for (int y = 0; y < 20; y++) {
          for (int x = 0; x < 120; x++) {
            final bool inside =
                x >= expectedX && x < expectedX + 2 && y >= 1 && y < 17;
            final int i = (y * 120 + x) * 4;
            expect(
              rgba.sublist(i, i + 4),
              inside ? const [255, 0, 0, 255] : const [0, 0, 0, 0],
              reason: '$direction $affinity at ($x, $y)',
            );
          }
        }
      }
    }
  }, variant: const TargetPlatformVariant({TargetPlatform.iOS}));
}
