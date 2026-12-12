// Authored: dispatch a real tap through a styled EditableText literal span.
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Controller extends TextEditingController {
  _Controller(this.tap) : super(text: 'AB');

  final TapGestureRecognizer tap;

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    return TextSpan(
      style: style,
      children: [
        const TextSpan(text: 'A'),
        TextSpan(text: 'B', recognizer: tap),
      ],
    );
  }
}

void main() {
  testWidgets('an editable literal span receives its real tap', (tester) async {
    var count = 0;
    final tap = TapGestureRecognizer()..onTap = () => count++;
    final controller = _Controller(tap);
    final focus = FocusNode();
    addTearDown(tap.dispose);
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 100,
            child: EditableText(
              controller: controller,
              focusNode: focus,
              readOnly: true,
              style: const TextStyle(
                fontFamily: 'Ahem',
                fontSize: 10,
                height: 1,
              ),
              cursorColor: const Color(0xff000000),
              backgroundCursorColor: const Color(0xff000000),
            ),
          ),
        ),
      ),
    );
    final origin = tester.getTopLeft(find.byType(EditableText));
    await tester.tapAt(origin + const Offset(5, 5));
    expect(count, 0);
    await tester.tapAt(origin + const Offset(15, 5));
    expect(count, 1);
  });
}
