import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Changing backdrop ownership preserves the clipped editor and its client',
    (tester) async {
      final first = BackdropKey();
      final second = BackdropKey();
      final explicit = BackdropKey();
      final frames = [
        (first, true, true, ui.ImageFilter.blur(sigmaX: 2, sigmaY: 2), first),
        (
          first,
          false,
          true,
          ui.ImageFilter.blur(sigmaX: 3, sigmaY: 3),
          explicit,
        ),
        (
          second,
          true,
          true,
          ui.ImageFilter.matrix(Matrix4.translationValues(24, 0, 0).storage),
          second,
        ),
        (first, true, false, ui.ImageFilter.blur(sigmaX: 4, sigmaY: 4), null),
        (first, true, true, ui.ImageFilter.blur(sigmaX: 2, sigmaY: 2), first),
        (second, true, true, ui.ImageFilter.blur(sigmaX: 2, sigmaY: 2), second),
      ];
      final index = ValueNotifier(0);
      final focus = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(index.dispose);
      addTearDown(focus.dispose);
      addTearDown(text.dispose);
      const key = ValueKey('editor');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: DefaultTextEditingShortcuts(
            child: Overlay.wrap(
              child: Center(
                child: SizedBox(
                  width: 180,
                  height: 40,
                  child: ValueListenableBuilder<int>(
                    valueListenable: index,
                    builder: (_, current, _) {
                      final (group, grouped, enabled, effect, _) =
                          frames[current];
                      final child = EditableText(
                        key: key,
                        focusNode: focus,
                        controller: text,
                        style: const TextStyle(
                          fontSize: 14,
                          color: Color(0xff000000),
                        ),
                        cursorColor: const Color(0xff000000),
                        backgroundCursorColor: const Color(0xff000000),
                      );
                      return ClipRect(
                        child: BackdropGroup(
                          backdropKey: group,
                          child: grouped
                              ? BackdropFilter.grouped(
                                  filter: effect,
                                  enabled: enabled,
                                  child: child,
                                )
                              : BackdropFilter(
                                  filter: effect,
                                  enabled: enabled,
                                  backdropGroupKey: explicit,
                                  child: child,
                                ),
                        ),
                      );
                    },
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
      final editor = tester.state(find.byKey(key));
      final render = tester.renderObject(find.byKey(key));
      const range = TextSelection(baseOffset: 1, extentOffset: 3);
      text.selection = range;
      await tester.pump();
      tester.testTextInput.log.clear();

      for (var i = 0; i < frames.length; i++) {
        index.value = i;
        await tester.pump();
        expect(tester.state(find.byKey(key)), same(editor));
        expect(tester.renderObject(find.byKey(key)), same(render));
        expect(tester.getSize(find.byKey(key)), const Size(180, 40));
        expect(focus.hasPrimaryFocus, isTrue);
        expect(tester.testTextInput.isVisible, isTrue);
        expect(text.selection, range);
        final layers = tester.layers.whereType<BackdropFilterLayer>();
        if (frames[i].$3) {
          expect(layers.single.backdropKey, frames[i].$5);
        } else {
          expect(layers, isEmpty);
        }
        expect(tester.layers.whereType<ClipRectLayer>(), isNotEmpty);
      }
      expect(
        tester.testTextInput.log.where(
          (call) => const [
            'TextInput.setClient',
            'TextInput.clearClient',
            'TextInput.hide',
          ].contains(call.method),
        ),
        isEmpty,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
      await tester.pump();
      expect(text.text, 'dft');
    },
  );
  testWidgets('Changing a grouped backdrop updates only the clipped pixels', (
    tester,
  ) async {
    final index = ValueNotifier(0);
    addTearDown(index.dispose);
    final first = BackdropKey();
    final second = BackdropKey();
    final explicit = BackdropKey();
    final matrix = ui.ImageFilter.matrix(
      Matrix4.translationValues(5, 0, 0).storage,
    );
    final frames = [
      (first, true, true),
      (first, false, true),
      (second, true, false),
      (second, true, true),
    ];
    final key = GlobalKey();
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            width: 60,
            height: 20,
            child: RepaintBoundary(
              key: key,
              child: Stack(
                children: [
                  const Positioned.fill(
                    child: ColoredBox(color: Color(0xffff0000)),
                  ),
                  const Positioned(
                    left: 30,
                    right: 0,
                    top: 0,
                    bottom: 0,
                    child: ColoredBox(color: Color(0xff0000ff)),
                  ),
                  Positioned(
                    left: 20,
                    top: 3,
                    width: 20,
                    height: 14,
                    child: ClipRect(
                      child: ValueListenableBuilder<int>(
                        valueListenable: index,
                        builder: (_, i, _) {
                          final (key, grouped, active) = frames[i];
                          const child = SizedBox.expand();
                          return BackdropGroup(
                            backdropKey: key,
                            child: grouped
                                ? BackdropFilter.grouped(
                                    filter: matrix,
                                    enabled: active,
                                    child: child,
                                  )
                                : BackdropFilter(
                                    filter: matrix,
                                    enabled: active,
                                    backdropGroupKey: explicit,
                                    child: child,
                                  ),
                          );
                        },
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    final render = tester.renderObject<RenderRepaintBoundary>(find.byKey(key));
    for (var i = 0; i < frames.length; i++) {
      index.value = i;
      await tester.pump();
      final rgba = (await tester.runAsync(() async {
        final image = await render.toImage();
        final rgba = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        image.dispose();
        return rgba.buffer.asUint8List();
      }))!;
      for (var y = 0; y < 20; y++) {
        for (var x = 0; x < 60; x++) {
          final at = (y * 60 + x) * 4;
          final red = x < 30 || (frames[i].$3 && x < 35 && y >= 3 && y < 17);
          expect(
            rgba.sublist(at, at + 4),
            red ? const [255, 0, 0, 255] : const [0, 0, 255, 255],
            reason: '$i: ($x, $y)',
          );
        }
      }
    }
  });
}
