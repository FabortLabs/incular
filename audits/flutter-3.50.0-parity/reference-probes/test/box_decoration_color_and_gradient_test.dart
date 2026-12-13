import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _stops = LinearGradient(colors: [Color(0xff00ff00), Color(0xff00ff00)]);

Future<List<int>> _centerPixel(ui.Image image) async {
  try {
    final data = (await image.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    ))!;
    return data.buffer
        .asUint8List(data.offsetInBytes + (8 * image.width + 8) * 4, 4)
        .toList();
  } finally {
    image.dispose();
  }
}

void main() {
  for (final color in <Color?>[
    null,
    const Color(0xffff0000),
    const Color(0x80ff0000),
    const Color(0x00ff0000),
  ]) {
    testWidgets('BoxDecoration color and gradient: $color', (tester) async {
      final decoration = BoxDecoration(color: color, gradient: _stops);
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      final painter = decoration.createBoxPainter();
      painter.paint(
        canvas,
        Offset.zero,
        const ImageConfiguration(size: Size.square(16)),
      );
      painter.dispose();
      final picture = recorder.endRecording();
      addTearDown(picture.dispose);
      final direct = (await tester.runAsync(
        () async => _centerPixel(await picture.toImage(16, 16)),
      ))!;
      final alpha = color == null ? 255 : (color.a * 255).round();
      expect(direct, <int>[0, alpha == 0 ? 0 : 255, 0, alpha]);
      for (final foreground in [false, true]) {
        final key = GlobalKey();
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: RepaintBoundary(
                key: key,
                child: Container(
                  width: 16,
                  height: 16,
                  decoration: foreground ? null : decoration,
                  foregroundDecoration: foreground ? decoration : null,
                  child: const SizedBox.expand(),
                ),
              ),
            ),
          ),
        );
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(key),
        );
        final mounted = (await tester.runAsync(
          () async => _centerPixel(await boundary.toImage()),
        ))!;
        expect(mounted, direct);
      }
    });
  }
  testWidgets('Changing gradient paint opacity retains a real editor', (
    tester,
  ) async {
    final focus = FocusNode();
    final text = TextEditingController(text: 'draft');
    addTearDown(focus.dispose);
    addTearDown(text.dispose);
    const key = ValueKey('gradient editor');
    Widget scene(int alpha, bool foreground) {
      final decoration = BoxDecoration(
        color: Color.fromARGB(alpha, 255, 0, 0),
        gradient: const LinearGradient(
          colors: [Color(0xffffffff), Color(0xff000000)],
        ),
      );
      return TestWidgetsApp(
        home: Align(
          alignment: Alignment.topLeft,
          child: Container(
            width: 200,
            height: 36,
            padding: const EdgeInsets.all(4),
            decoration: foreground ? null : decoration,
            foregroundDecoration: foreground ? decoration : null,
            child: EditableText(
              key: key,
              controller: text,
              focusNode: focus,
              style: const TextStyle(color: Color(0xff000000)),
              cursorColor: const Color(0xff000000),
              backgroundCursorColor: const Color(0xff888888),
            ),
          ),
        ),
      );
    }

    await tester.pumpWidget(scene(255, false));
    final editor = find.byKey(key);
    await tester.tap(editor);
    await tester.pump();
    final element = tester.element(editor);
    final render = tester.renderObject(editor);
    const range = TextSelection(baseOffset: 1, extentOffset: 3);
    text.selection = range;
    for (final (alpha, foreground) in [
      (128, true),
      (0, false),
      (255, true),
      (128, false),
      (255, false),
    ]) {
      await tester.pumpWidget(scene(alpha, foreground));
      expect(tester.element(editor), same(element));
      expect(tester.renderObject(editor), same(render));
      expect(focus.hasPrimaryFocus, isTrue);
      expect(tester.testTextInput.isVisible, isTrue);
      expect(text.selection, range);
    }
    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    expect(text.text, 'dft');
  });
}
