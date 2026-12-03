import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'iOS single-line editors opt into touch scrolling with explicit physics',
    (WidgetTester tester) async {
      for (final (ScrollPhysics? physics, bool moves)
          in <(ScrollPhysics?, bool)>[
            (null, false),
            (const NeverScrollableScrollPhysics(), false),
            (const ClampingScrollPhysics(), true),
          ]) {
        final TextEditingController text = TextEditingController(
          text: 'This is a long string that should overflow the text editor.',
        );
        final FocusNode focus = FocusNode();
        final ScrollController scroll = ScrollController();
        addTearDown(text.dispose);
        addTearDown(focus.dispose);
        addTearDown(scroll.dispose);
        await tester.pumpWidget(
          MediaQuery(
            data: const MediaQueryData(),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: Center(
                child: SizedBox(
                  width: 100,
                  child: EditableText(
                    key: ObjectKey(text),
                    controller: text,
                    focusNode: focus,
                    scrollController: scroll,
                    scrollPhysics: physics,
                    style: const TextStyle(fontSize: 14),
                    cursorColor: const Color(0xff000000),
                    backgroundCursorColor: const Color(0xff000000),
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
        await gesture.moveBy(const Offset(-20, 0));
        await tester.pump(const Duration(milliseconds: 30));
        await gesture.moveBy(const Offset(-80, 0));
        await tester.pump(const Duration(milliseconds: 30));
        expect(scroll.offset, moves ? 80 : 0);
        if (moves) {
          expect(focus.hasFocus, false);
          expect(text.selection.isValid, false);
        }
        await tester.pump(const Duration(milliseconds: 100));
        await gesture.up();
        await tester.pumpAndSettle();
        expect(scroll.offset, moves ? 80 : 0);
      }
      await tester.pumpWidget(const SizedBox.shrink());
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{TargetPlatform.iOS}),
  );
}
