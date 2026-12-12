import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const inlineKey = ValueKey('inline words');

class InlineController extends TextEditingController {
  InlineController() : super(text: 'test\uFFFC');

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    return TextSpan(
      style: style,
      text: 'test',
      children: const [
        WidgetSpan(
          child: Text(
            'one two',
            key: inlineKey,
            style: TextStyle(fontFamily: 'Ahem', fontSize: 14, height: 1),
          ),
        ),
      ],
    );
  }
}

void main() {
  testWidgets('raw editable inline widths follow their own scaling contract', (
    tester,
  ) async {
    final controller = InlineController();
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    Widget scene(double scale) => Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: SizedBox(
          width: 600,
          child: EditableText(
            controller: controller,
            focusNode: focus,
            style: const TextStyle(fontFamily: 'Ahem', fontSize: 10, height: 1),
            textScaler: TextScaler.linear(scale),
            cursorColor: const Color(0xff000000),
            backgroundCursorColor: const Color(0x00000000),
            cursorWidth: 0,
            minLines: 2,
            maxLines: 2,
          ),
        ),
      ),
    );
    final samples = <(double, double, double, double, double)>[];
    for (final scale in [1.0, 2.0]) {
      await tester.pumpWidget(scene(scale));
      final render = tester.renderObject<RenderEditable>(
        find.descendant(
          of: find.byType(EditableText),
          matching: find.byWidgetPredicate(
            (widget) => widget.runtimeType.toString() == '_Editable',
          ),
        ),
      );
      samples.add((
        render.getMinIntrinsicWidth(1000),
        render.getMaxIntrinsicWidth(1000),
        render.getMinIntrinsicHeight(1000),
        tester.getSize(find.byKey(inlineKey)).width,
        tester.getRect(find.byKey(inlineKey)).width,
      ));
    }
    for (final (index, minWidth, maxWidth, height, paintedWidth) in [
      (0, 42, 139, 20, 98),
      (1, 84, 277, 40, 196),
    ]) {
      final (
        measuredMin,
        measuredMax,
        measuredHeight,
        childWidth,
        childPaintedWidth,
      ) = samples[index];
      expect(measuredMin, closeTo(minWidth, 0.002));
      expect(measuredMax, closeTo(maxWidth, 0.002));
      expect(measuredHeight, height);
      expect(childWidth, closeTo(98, 0.002));
      expect(childPaintedWidth, closeTo(paintedWidth, 0.002));
    }
  });
}
