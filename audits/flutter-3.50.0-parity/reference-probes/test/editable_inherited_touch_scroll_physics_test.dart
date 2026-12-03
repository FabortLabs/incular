import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _NeverScrollBehavior extends ScrollBehavior {
  const _NeverScrollBehavior();

  @override
  ScrollPhysics getScrollPhysics(BuildContext context) =>
      const NeverScrollableScrollPhysics();
}

void main() {
  testWidgets(
    'editable touch scroll composes local physics with surrounding policy',
    (WidgetTester tester) async {
      for (final (bool multiline, ScrollPhysics? local, bool moves)
          in <(bool, ScrollPhysics?, bool)>[
            (false, const ClampingScrollPhysics(), false),
            (true, null, false),
            (false, const AlwaysScrollableScrollPhysics(), true),
          ]) {
        final text = TextEditingController(
          text: multiline
              ? 'Long line\n' * 20
              : 'This is a long line that overflows the editor.',
        );
        final focus = FocusNode();
        final scroll = ScrollController();
        addTearDown(text.dispose);
        addTearDown(focus.dispose);
        addTearDown(scroll.dispose);
        await tester.pumpWidget(
          MediaQuery(
            data: const MediaQueryData(),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: ScrollConfiguration(
                behavior: const _NeverScrollBehavior(),
                child: Align(
                  alignment: Alignment.center,
                  child: SizedBox(
                    width: 100,
                    height: multiline ? 28 : null,
                    child: EditableText(
                      key: ObjectKey(text),
                      controller: text,
                      focusNode: focus,
                      scrollController: scroll,
                      scrollPhysics: local,
                      maxLines: multiline ? null : 1,
                      style: const TextStyle(fontSize: 14),
                      cursorColor: const Color(0xff000000),
                      backgroundCursorColor: const Color(0xff000000),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        expect(scroll.offset, 0);
        expect(scroll.position.maxScrollExtent, greaterThan(100));
        final gesture = await tester.startGesture(
          tester.getCenter(find.byType(EditableText)),
        );
        await gesture.moveBy(
          multiline ? const Offset(0, -20) : const Offset(-20, 0),
        );
        await tester.pump(const Duration(milliseconds: 30));
        await gesture.moveBy(
          multiline ? const Offset(0, -80) : const Offset(-80, 0),
        );
        await tester.pump(const Duration(milliseconds: 100));
        expect(scroll.offset, moves ? 80 : 0);
        await gesture.up();
        await tester.pumpAndSettle();
        expect(scroll.offset, moves ? 80 : 0);
        if (moves) {
          expect(focus.hasFocus, false);
          expect(text.selection.isValid, false);
        }
      }
      await tester.pumpWidget(const SizedBox.shrink());
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{TargetPlatform.iOS}),
  );
}
