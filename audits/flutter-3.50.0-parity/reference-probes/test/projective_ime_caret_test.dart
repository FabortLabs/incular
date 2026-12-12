import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'The focused editor reports a local caret with a live projective transform',
    (tester) async {
      final controller = TextEditingController.fromValue(
        const TextEditingValue(
          text: 'aaaaaaaaaa',
          selection: TextSelection.collapsed(offset: 10),
        ),
      );
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);

      Widget scene(double strength) => Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: Transform(
            transform: Matrix4.identity()..setEntry(3, 1, strength),
            child: SizedBox(
              width: 400,
              child: EditableText(
                controller: controller,
                focusNode: focus,
                style: const TextStyle(fontFamily: 'Ahem', fontSize: 14),
                cursorColor: const Color(0xFF000000),
                backgroundCursorColor: const Color(0xFFFFFFFF),
              ),
            ),
          ),
        ),
      );
      Iterable<MethodCall> calls(String name) =>
          tester.testTextInput.log.where((call) => call.method == name);
      Rect readCaret(MethodCall call) {
        final args = call.arguments as Map<Object?, Object?>;
        double field(String name) => (args[name] as num).toDouble();
        return Rect.fromLTWH(
          field('x'),
          field('y'),
          field('width'),
          field('height'),
        );
      }

      Matrix4 readTransform() {
        final args =
            calls('TextInput.setEditableSizeAndTransform').last.arguments
                as Map<Object?, Object?>;
        return Matrix4.fromList(
          (args['transform'] as List<Object?>)
              .map((value) => (value as num).toDouble())
              .toList(),
        );
      }

      await tester.pumpWidget(scene(0.01));
      await tester.showKeyboard(find.byType(EditableText));
      await tester.pump();
      final caret = readCaret(calls('TextInput.setCaretRect').last);
      expect(caret, const Rect.fromLTWH(140, 0, 2, 14));
      final before = MatrixUtils.transformRect(readTransform(), caret);
      expect(before.left, closeTo(140 / 1.14, 0.001));
      expect(before.right, closeTo(142, 0.001));
      expect(before.bottom, closeTo(14 / 1.14, 0.001));
      final editor = tester.state<EditableTextState>(find.byType(EditableText));

      tester.testTextInput.log.clear();
      await tester.pumpWidget(scene(0.02));
      await tester.pump();
      expect(
        tester.state<EditableTextState>(find.byType(EditableText)),
        same(editor),
      );
      expect(focus.hasPrimaryFocus, isTrue);
      expect(calls('TextInput.setClient'), isEmpty);
      expect(calls('TextInput.clearClient'), isEmpty);
      final after = MatrixUtils.transformRect(readTransform(), caret);
      expect(after.left, closeTo(140 / 1.28, 0.001));
      expect(after.right, closeTo(142, 0.001));
      expect(after.bottom, closeTo(14 / 1.28, 0.001));
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );
}
