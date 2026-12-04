import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Toggling a matrix image filter leaves the same editor connected',
    (tester) async {
      final enabled = ValueNotifier(true);
      final controller = TextEditingController(text: 'draft');
      final focus = FocusNode();
      addTearDown(enabled.dispose);
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      final matrix = Matrix4.translationValues(24, 0, 0).storage;
      const key = ValueKey('matrix-filtered editor');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: DefaultTextEditingShortcuts(
            child: Overlay.wrap(
              child: Center(
                child: SizedBox(
                  width: 180,
                  height: 40,
                  child: ValueListenableBuilder<bool>(
                    valueListenable: enabled,
                    builder: (_, active, _) => ImageFiltered(
                      enabled: active,
                      imageFilter: ui.ImageFilter.matrix(matrix),
                      child: EditableText(
                        key: key,
                        focusNode: focus,
                        controller: controller,
                        style: const TextStyle(
                          fontSize: 14,
                          color: Color(0xff000000),
                        ),
                        cursorColor: const Color(0xff000000),
                        backgroundCursorColor: const Color(0xff000000),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tapAt(
        tester.getTopLeft(find.byKey(key)) + const Offset(8, 8),
      );
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      expect(tester.testTextInput.isVisible, isTrue);
      final editor = tester.state(find.byKey(key));
      final render = tester.renderObject(find.byKey(key));
      final origin = tester.getTopLeft(find.byKey(key));
      const range = TextSelection(baseOffset: 1, extentOffset: 3);
      controller.selection = range;
      await tester.pump();
      tester.testTextInput.log.clear();

      for (final active in [false, true, false]) {
        enabled.value = active;
        await tester.pump();
        expect(tester.state(find.byKey(key)), same(editor));
        expect(tester.renderObject(find.byKey(key)), same(render));
        expect(tester.getTopLeft(find.byKey(key)), origin);
        expect(focus.hasPrimaryFocus, isTrue);
        expect(controller.selection, range);
        expect(tester.testTextInput.isVisible, isTrue);
      }
      expect(
        tester.testTextInput.log.where(
          (call) => const [
            'TextInput.clearClient',
            'TextInput.hide',
            'TextInput.setClient',
          ].contains(call.method),
        ),
        isEmpty,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
      await tester.pump();
      expect(controller.text, 'dft');
    },
  );
  testWidgets('The same matrix filter toggles exact translated pixels', (
    tester,
  ) async {
    final enabled = ValueNotifier(true);
    addTearDown(enabled.dispose);
    final matrix = Matrix4.translationValues(24, 0, 0).storage;
    final boundary = GlobalKey();
    await tester.pumpWidget(
      Center(
        child: SizedBox(
          width: 60,
          height: 40,
          child: RepaintBoundary(
            key: boundary,
            child: Align(
              alignment: Alignment.topLeft,
              child: ValueListenableBuilder<bool>(
                valueListenable: enabled,
                builder: (_, active, _) => ImageFiltered(
                  enabled: active,
                  imageFilter: ui.ImageFilter.matrix(matrix),
                  child: const SizedBox(
                    width: 12,
                    height: 10,
                    child: ColoredBox(color: Color(0xffff0000)),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final render = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(boundary),
    );
    for (final active in [true, false, true, false]) {
      enabled.value = active;
      await tester.pump();
      final rgba = (await tester.runAsync(() async {
        final image = await render.toImage();
        final rgba = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        image.dispose();
        return rgba.buffer.asUint8List();
      }))!;
      final left = active ? 24 : 0;
      for (var y = 0; y < 40; y++) {
        for (var x = 0; x < 60; x++) {
          final index = (y * 60 + x) * 4;
          final expected = y < 10 && x >= left && x < left + 12
              ? const [255, 0, 0, 255]
              : const [0, 0, 0, 0];
          expect(
            rgba.sublist(index, index + 4),
            expected,
            reason: '$active: ($x, $y)',
          );
        }
      }
    }
  });
}
