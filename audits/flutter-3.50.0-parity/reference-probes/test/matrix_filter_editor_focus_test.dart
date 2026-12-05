import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final shift = ui.ImageFilter.matrix(
    Matrix4.translationValues(24, 0, 0).storage,
  );
  final collapsed = ui.ImageFilter.matrix(
    Matrix4.diagonal3Values(0, 0, 1).storage,
  );
  const color = ui.ColorFilter.mode(Color(0xffff0000), ui.BlendMode.srcIn);
  final combined = ui.ImageFilter.compose(outer: shift, inner: color);
  final uniformBlur = ui.ImageFilter.blur(sigmaX: 3, sigmaY: 3);
  testWidgets('uniform Gaussian edits retain the same filter layer', (
    tester,
  ) async {
    ImageFilterLayer? layer;
    for (final sigma in [5.0, 10.0, 7.0, 12.0]) {
      final filter = ui.ImageFilter.blur(sigmaX: sigma, sigmaY: sigma);
      await tester.pumpWidget(
        Center(
          child: ImageFiltered(
            imageFilter: filter,
            child: const SizedBox.square(
              dimension: 40,
              child: ColoredBox(color: Color(0xffff0000)),
            ),
          ),
        ),
      );
      final actual = tester.layers.whereType<ImageFilterLayer>().single;
      layer ??= actual;
      expect(actual, same(layer));
      expect(actual.imageFilter, filter);
    }
  });
  for (final (name, initial, replacements)
      in <(String, ui.ImageFilter, List<(ui.ImageFilter, bool)>)>[
        (
          'Toggling a matrix',
          shift,
          [(shift, false), (shift, true), (shift, false)],
        ),
        (
          'Toggling a color',
          color,
          [(color, false), (color, true), (color, false)],
        ),
        (
          'Toggling a composed',
          combined,
          [(combined, false), (combined, true), (combined, false)],
        ),
        (
          'Toggling a singular matrix',
          collapsed,
          [(collapsed, false), (collapsed, true), (collapsed, false)],
        ),
        (
          'Changing the selected',
          shift,
          [(color, true), (combined, true), (color, false), (shift, true)],
        ),
        (
          'Changing a uniform blur to a matrix',
          uniformBlur,
          [(shift, true), (uniformBlur, false), (uniformBlur, true)],
        ),
      ]) {
    testWidgets('$name image filter leaves the same editor connected', (
      tester,
    ) async {
      final current = ValueNotifier<(ui.ImageFilter, bool)>((initial, true));
      final controller = TextEditingController(text: 'draft');
      final focus = FocusNode();
      addTearDown(current.dispose);
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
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
                  child: ValueListenableBuilder<(ui.ImageFilter, bool)>(
                    valueListenable: current,
                    builder: (_, state, _) => ImageFiltered(
                      enabled: state.$2,
                      imageFilter: state.$1,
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

      for (final next in replacements) {
        current.value = next;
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
    });
  }
  for (final (name, imageFilter, translates, colors, singular) in [
    ('matrix', shift, true, false, false),
    ('color', color, false, true, false),
    (
      'composed color and matrix',
      ui.ImageFilter.compose(outer: shift, inner: color),
      true,
      true,
      false,
    ),
    ('singular matrix', collapsed, false, false, true),
  ]) {
    testWidgets('Toggling the $name filter produces exact pixels', (
      tester,
    ) async {
      final enabled = ValueNotifier(true);
      addTearDown(enabled.dispose);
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
                    imageFilter: imageFilter,
                    child: const SizedBox(
                      width: 12,
                      height: 10,
                      child: ColoredBox(color: Color(0xff0000ff)),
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
        final left = active && translates ? 24 : 0;
        final inside = active && colors
            ? const [255, 0, 0, 255]
            : const [0, 0, 255, 255];
        for (var y = 0; y < 40; y++) {
          for (var x = 0; x < 60; x++) {
            final index = (y * 60 + x) * 4;
            final expected =
                !(active && singular) && y < 10 && x >= left && x < left + 12
                ? inside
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
}
