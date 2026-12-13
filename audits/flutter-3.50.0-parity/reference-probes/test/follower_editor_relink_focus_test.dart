import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A hidden unlinked follower does not discard its editor or input client',
    (tester) async {
      const initial = Offset(40, 20);
      final target = ValueNotifier<(Offset?, bool)>((initial, false));
      final focus = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(target.dispose);
      addTearDown(focus.dispose);
      addTearDown(text.dispose);
      final link = LayerLink();
      const editor = ValueKey('follower editor');
      const tap = Offset(53, 31);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: DefaultTextEditingShortcuts(
            child: Overlay.wrap(
              child: ValueListenableBuilder<(Offset?, bool)>(
                valueListenable: target,
                builder: (_, state, _) => Stack(
                  children: [
                    if (state.$1 case final present?)
                      Positioned(
                        key: const ValueKey('leader slot'),
                        left: present.dx,
                        top: present.dy,
                        child: CompositedTransformTarget(
                          link: link,
                          child: const SizedBox.square(dimension: 20),
                        ),
                      ),
                    Positioned(
                      key: const ValueKey('follower slot'),
                      left: 0,
                      top: 0,
                      child: CompositedTransformFollower(
                        link: link,
                        offset: const Offset(5, 3),
                        showWhenUnlinked: state.$2,
                        child: SizedBox(
                          width: 140,
                          height: 40,
                          child: EditableText(
                            key: editor,
                            focusNode: focus,
                            controller: text,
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
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tapAt(tap);
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      final state = tester.state(find.byKey(editor));
      final render = tester.renderObject(find.byKey(editor));
      const selected = TextSelection(baseOffset: 1, extentOffset: 3);
      text.selection = selected;
      await tester.pump();
      tester.testTextInput.log.clear();

      target.value = (const Offset(60, 35), false);
      await tester.pump();
      final transforms = tester.testTextInput.log.where(
        (call) => call.method == 'TextInput.setEditableSizeAndTransform',
      );
      final transform = (transforms.last.arguments as Map)['transform'] as List;
      expect(transform[12], 65);
      expect(transform[13], 38);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(text.selection, selected);
      expect(tester.state(find.byKey(editor)), same(state));

      tester.testTextInput.log.clear();
      target.value = (null, false);
      await tester.pump();
      final fallback = (transforms.last.arguments as Map)['transform'] as List;
      expect(fallback[12], 0);
      expect(fallback[13], 0);
      expect(tester.state(find.byKey(editor)), same(state));
      expect(tester.renderObject(find.byKey(editor)), same(render));
      expect(focus.hasPrimaryFocus, isTrue);
      expect(text.selection, selected);
      expect(tester.testTextInput.isVisible, isTrue);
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

      focus.unfocus();
      await tester.pump();
      await tester.tapAt(tap);
      await tester.pump();
      expect(focus.hasPrimaryFocus, isFalse);
      target.value = (null, true);
      await tester.pump();
      await tester.tapAt(const Offset(8, 8));
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      expect(tester.state(find.byKey(editor)), same(state));
      focus.unfocus();
      await tester.pump();

      target.value = (initial, false);
      await tester.pump();
      await tester.tapAt(tap);
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      expect(tester.testTextInput.isVisible, isTrue);
      expect(tester.state(find.byKey(editor)), same(state));
    },
  );
  testWidgets('Unlinking and relinking leave no stale follower pixels', (
    tester,
  ) async {
    const targets = [Offset(8, 4), null, Offset(20, 7), null];
    final index = ValueNotifier(0);
    addTearDown(index.dispose);
    final boundary = GlobalKey();
    final link = LayerLink();
    const delta = Offset(3, 2);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            width: 40,
            height: 20,
            child: RepaintBoundary(
              key: boundary,
              child: ValueListenableBuilder<int>(
                valueListenable: index,
                builder: (_, frame, _) {
                  final target = targets[frame];
                  return Stack(
                    children: [
                      if (target != null)
                        Positioned(
                          key: const ValueKey('leader slot'),
                          left: target.dx,
                          top: target.dy,
                          child: CompositedTransformTarget(
                            link: link,
                            child: const SizedBox.square(dimension: 4),
                          ),
                        ),
                      Positioned(
                        key: const ValueKey('follower slot'),
                        left: 0,
                        top: 0,
                        child: CompositedTransformFollower(
                          link: link,
                          showWhenUnlinked: false,
                          offset: delta,
                          child: const SizedBox(
                            width: 8,
                            height: 5,
                            child: ColoredBox(color: Color(0xffff0000)),
                          ),
                        ),
                      ),
                    ],
                  );
                },
              ),
            ),
          ),
        ),
      ),
    );
    final render = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(boundary),
    );
    for (var i = 0; i < targets.length; i++) {
      index.value = i;
      await tester.pump();
      final rgba = (await tester.runAsync(() async {
        final image = await render.toImage();
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        image.dispose();
        return data.buffer.asUint8List();
      }))!;
      final target = targets[i];
      final box = target == null
          ? Rect.zero
          : (target + delta) & const Size(8, 5);
      for (var y = 0; y < 20; y++) {
        for (var x = 0; x < 40; x++) {
          final at = (y * 40 + x) * 4;
          final expected = box.contains(Offset(x + .5, y + .5))
              ? const [255, 0, 0, 255]
              : const [0, 0, 0, 0];
          expect(
            rgba.sublist(at, at + 4),
            expected,
            reason: 'frame $i at ($x, $y)',
          );
        }
      }
    }
  });
}
