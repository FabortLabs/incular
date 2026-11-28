import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const source = 'a b c\na b c d e f g';
const highlight = Color(0xffffff00);

void main() {
  testWidgets(
    'unconfigured editable width highlights only the selected glyph runs',
    (tester) async {
      final controller = TextEditingController(text: source);
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        const MediaQuery(data: MediaQueryData(), child: SizedBox.shrink()),
      );
      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: EditableText(
                controller: controller,
                focusNode: focus,
                maxLines: null,
                style: const TextStyle(
                  fontFamily: 'FlutterTest',
                  fontSize: 14,
                  height: 2,
                ),
                cursorColor: const Color(0xff2196f3),
                backgroundCursorColor: const Color(0xff9e9e9e),
                selectionColor: highlight,
                keyboardType: TextInputType.text,
              ),
            ),
          ),
        ),
      );
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: source.length,
      );
      await tester.pump();
      final editable = tester.allRenderObjects
          .whereType<RenderEditable>()
          .single;
      expect(editable.selectionWidthStyle, ui.BoxWidthStyle.tight);
      expect(focus.hasFocus, isFalse);
      final highlights = editable
          .getBoxesForSelection(controller.selection)
          .map((box) => box.toRect())
          .where((rect) => rect.width > 0)
          .toList();
      expect(highlights.map((rect) => rect.width), [70.0, 182.0]);
      expect(highlights, [
        const Rect.fromLTRB(0, 10.5, 70, 33.25),
        const Rect.fromLTRB(0, 33.25, 182, 56),
      ]);
      expect(
        editable,
        paints
          ..rect(color: highlight, rect: highlights.first)
          ..rect(color: highlight, rect: highlights.last),
      );
      print('$defaultTargetPlatform highlights: $highlights');
    },
    variant: TargetPlatformVariant.all(),
  );
}
