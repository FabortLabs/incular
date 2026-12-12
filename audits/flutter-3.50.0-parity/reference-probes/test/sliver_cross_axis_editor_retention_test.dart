import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final bool capped in <bool>[false, true]) {
    testWidgets('cross-axis lane retains the focused editor (capped=$capped)',
        (WidgetTester tester) async {
      final GlobalKey editor = GlobalKey();
      final ScrollController scroll = ScrollController();
      final FocusNode focus = FocusNode();
      final TextEditingController editing = TextEditingController(text: 'draft');
      addTearDown(scroll.dispose);
      addTearDown(focus.dispose);
      addTearDown(editing.dispose);
      Widget lane = SliverFixedExtentList(
        itemExtent: 40,
        delegate: SliverChildBuilderDelegate(
          (BuildContext context, int index) => index == 0
              ? EditableText(
                  key: editor,
                  controller: editing,
                  focusNode: focus,
                  style: const TextStyle(fontSize: 14),
                  cursorColor: const Color(0xff000000),
                  backgroundCursorColor: const Color(0xffffffff),
                )
              : const SizedBox(),
          childCount: 60,
        ),
      );
      if (capped) {
        lane = SliverConstrainedCrossAxis(maxExtent: 100, sliver: lane);
      }
      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(size: Size(800, 600)),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: SizedBox(
                width: 300,
                height: 300,
                child: CustomScrollView(
                  controller: scroll,
                  cacheExtent: 0,
                  slivers: <Widget>[
                    SliverCrossAxisGroup(slivers: <Widget>[
                      lane,
                      SliverFixedExtentList(
                        itemExtent: 40,
                        delegate: SliverChildBuilderDelegate(
                          (BuildContext context, int index) => const SizedBox(),
                          childCount: 60,
                        ),
                      ),
                    ]),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final State<StatefulWidget>? original = editor.currentState;
      expect(original, isNotNull);
      focus.requestFocus();
      await tester.pump();
      expect(focus.hasFocus, isTrue);

      scroll.jumpTo(1200);
      await tester.pump();
      expect(editor.currentState, same(original));
      expect(focus.hasFocus, isTrue);

      focus.unfocus();
      await tester.pump();
      expect(editor.currentState, isNull);
      scroll.jumpTo(0);
      await tester.pump();
      expect(editor.currentState, isNotNull);
      expect(editor.currentState, isNot(same(original)));
      expect(editing.text, 'draft');
    });
  }
}
