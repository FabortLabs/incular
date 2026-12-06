import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _CounterTile extends StatefulWidget {
  const _CounterTile({super.key});

  @override
  State<_CounterTile> createState() => _CounterTileState();
}

class _CounterTileState extends State<_CounterTile> {
  int count = 0;

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () => setState(() => count++),
      child: Text('tile 5: $count'),
    );
  }
}

void main() {
  for (final initialLookup in [false, true]) {
    testWidgets(
      'Updating the grid index lookup retains the tile: $initialLookup',
      (tester) async {
        Widget scene(bool lookup, int columns) => Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            slivers: [
              SliverGrid(
                delegate: SliverChildBuilderDelegate(
                  (_, index) => index == 5
                      ? const _CounterTile(key: ValueKey<int>(5))
                      : SizedBox(key: ValueKey<int>(index)),
                  childCount: 12,
                  findChildIndexCallback: lookup
                      ? (key) => (key as ValueKey<int>).value
                      : null,
                ),
                gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                  crossAxisCount: columns,
                  mainAxisExtent: 55,
                ),
              ),
            ],
          ),
        );
        await tester.pumpWidget(scene(initialLookup, 4));
        await tester.tap(find.text('tile 5: 0'));
        await tester.pump();
        final selected = find.text('tile 5: 1');
        final original = tester.element(selected);
        expect(tester.getTopLeft(selected), const Offset(200, 55));

        await tester.pumpWidget(scene(!initialLookup, 2));
        expect(tester.element(selected), same(original));
        expect(tester.getTopLeft(selected), const Offset(400, 110));

        await tester.pumpWidget(scene(initialLookup, 4));
        expect(tester.element(selected), same(original));
        expect(tester.getTopLeft(selected), const Offset(200, 55));
      },
    );
  }

  testWidgets(
    'Updating lookup keeps the focused editor while it is offscreen',
    (tester) async {
      final controller = ScrollController();
      final editor = TextEditingController();
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(editor.dispose);
      addTearDown(focus.dispose);
      const editorKey = ValueKey<int>(5);
      Widget scene(bool lookup, int columns) => Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          cacheExtent: 0,
          controller: controller,
          slivers: [
            SliverGrid(
              delegate: SliverChildBuilderDelegate(
                (_, index) => index == 5
                    ? EditableText(
                        key: editorKey,
                        controller: editor,
                        focusNode: focus,
                        style: const TextStyle(color: Color(0xff000000)),
                        cursorColor: const Color(0xff000000),
                        backgroundCursorColor: const Color(0xffffffff),
                      )
                    : SizedBox(key: ValueKey<int>(index)),
                childCount: 120,
                findChildIndexCallback: lookup ? (_) => null : null,
              ),
              gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                crossAxisCount: columns,
                mainAxisExtent: 55,
              ),
            ),
          ],
        ),
      );
      await tester.pumpWidget(scene(false, 4));
      final finder = find.byKey(editorKey);
      await tester.showKeyboard(finder);
      final original = tester.element(finder);
      expect(focus.hasPrimaryFocus, isTrue);
      tester.testTextInput.log.clear();
      for (final (lookup, columns, origin, input) in [
        (true, 2, const Offset(400, 110), 'x'),
        (false, 4, const Offset(200, 55), 'xy'),
      ]) {
        controller.jumpTo(900);
        await tester.pump();
        expect(focus.hasPrimaryFocus, isTrue);
        await tester.pumpWidget(scene(lookup, columns));
        expect(focus.hasPrimaryFocus, isTrue);
        expect(tester.testTextInput.isVisible, isTrue);
        controller.jumpTo(0);
        await tester.pump();
        expect(tester.element(finder), same(original));
        expect(tester.getTopLeft(finder), origin);
        tester.testTextInput.enterText(input);
        await tester.pump();
        expect(editor.text, input);
      }
      expect(
        tester.testTextInput.log.where(
          (method) => method.method == 'TextInput.setClient',
        ),
        isEmpty,
      );
    },
  );
}
