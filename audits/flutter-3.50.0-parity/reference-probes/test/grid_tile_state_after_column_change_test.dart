import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _CounterTile extends StatefulWidget {
  const _CounterTile({
    super.key,
    required this.index,
    this.onAttachment,
    this.keepAlive = false,
  });

  final int index;
  final ValueChanged<bool>? onAttachment;
  final bool keepAlive;

  @override
  State<_CounterTile> createState() => _CounterTileState();
}

class _CounterTileState extends State<_CounterTile>
    with AutomaticKeepAliveClientMixin<_CounterTile> {
  int count = 0;
  @override
  bool get wantKeepAlive => widget.keepAlive;

  @override
  void activate() {
    super.activate();
    widget.onAttachment?.call(true);
  }

  @override
  void deactivate() {
    widget.onAttachment?.call(false);
    super.deactivate();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () => setState(() => count++),
      child: Text('tile ${widget.index}: $count'),
    );
  }
}

void main() {
  testWidgets('Grid reflow keeps a tile beside other slivers', (tester) async {
    Widget scene(int columns) => Directionality(
      textDirection: TextDirection.ltr,
      child: CustomScrollView(
        slivers: [
          const SliverToBoxAdapter(child: SizedBox(height: 40)),
          SliverGrid(
            gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
              crossAxisCount: columns,
              mainAxisExtent: 55,
            ),
            delegate: SliverChildListDelegate(
              List<Widget>.generate(12, (index) => _CounterTile(index: index)),
            ),
          ),
          const SliverToBoxAdapter(child: SizedBox(height: 140)),
        ],
      ),
    );
    await tester.pumpWidget(scene(4));
    expect(tester.getTopLeft(find.text('tile 5: 0')), const Offset(200, 95));
    await tester.tap(find.text('tile 5: 0'));
    await tester.pump();
    final selected = find.text('tile 5: 1');
    final element = tester.element(selected);
    await tester.pumpWidget(scene(2));
    expect(tester.element(selected), same(element));
    expect(tester.getTopLeft(selected), const Offset(400, 150));
  });

  testWidgets('A parked tile keeps state through column reflow', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    Widget scene(int columns) => Directionality(
      textDirection: TextDirection.ltr,
      child: GridView(
        controller: controller,
        gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
          crossAxisCount: columns,
          mainAxisExtent: 55,
        ),
        children: List<Widget>.generate(
          120,
          (index) => _CounterTile(index: index, keepAlive: index == 5),
        ),
      ),
    );
    await tester.pumpWidget(scene(4));
    await tester.tap(find.text('tile 5: 0'));
    await tester.pump();
    final selected = find.text('tile 5: 1');
    final element = tester.element(selected);

    controller.jumpTo(900);
    await tester.pump();
    expect(selected, findsNothing);
    await tester.pumpWidget(scene(2));
    expect(selected, findsNothing);
    controller.jumpTo(0);
    await tester.pump();
    expect(tester.element(selected), same(element));
    expect(tester.getTopLeft(selected), const Offset(400, 110));
  });

  testWidgets('A focused grid editor still accepts input after reflow', (
    tester,
  ) async {
    final focus = FocusNode();
    final text = TextEditingController();
    addTearDown(focus.dispose);
    addTearDown(text.dispose);

    Widget scene(int columns) => Directionality(
      textDirection: TextDirection.ltr,
      child: GridView(
        gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
          crossAxisCount: columns,
          mainAxisExtent: 55,
        ),
        children: List<Widget>.generate(12, (index) {
          if (index != 5) return const SizedBox();
          return EditableText(
            controller: text,
            focusNode: focus,
            style: const TextStyle(color: Color(0xff000000), fontSize: 16),
            cursorColor: const Color(0xff000000),
            backgroundCursorColor: const Color(0xffeeeeee),
          );
        }),
      ),
    );
    final editor = find.byType(EditableText);
    await tester.pumpWidget(scene(4));
    await tester.tap(editor);
    await tester.pump();
    expect(focus.hasPrimaryFocus, isTrue);
    final element = tester.element(editor);
    await tester.pumpWidget(scene(2));
    expect(tester.element(editor), same(element));
    expect(focus.hasPrimaryFocus, isTrue);
    tester.testTextInput.enterText('x');
    await tester.pump();
    expect(text.text, 'x');
  });

  testWidgets('A surviving grid tile keeps state when its row changes', (
    tester,
  ) async {
    for (final resize in [false, true]) {
      final attachments = <bool>[];
      Widget scene(bool after) => Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: resize && after ? 400 : 800,
            height: 600,
            child: GridView(
              gridDelegate: resize
                  ? const SliverGridDelegateWithMaxCrossAxisExtent(
                      maxCrossAxisExtent: 200,
                      mainAxisExtent: 55,
                    )
                  : SliverGridDelegateWithFixedCrossAxisCount(
                      crossAxisCount: after ? 2 : 4,
                      mainAxisExtent: 55,
                    ),
              children: List<Widget>.generate(
                12,
                (index) => _CounterTile(
                  index: index,
                  onAttachment: index == 5 ? attachments.add : null,
                ),
              ),
            ),
          ),
        ),
      );

      await tester.pumpWidget(scene(false));
      expect(tester.getTopLeft(find.text('tile 5: 0')), const Offset(200, 55));
      await tester.tap(find.text('tile 5: 0'));
      await tester.pump();
      final element = tester.element(find.text('tile 5: 1'));
      await tester.pumpWidget(scene(true));
      expect(tester.element(find.text('tile 5: 1')), same(element));
      expect(
        tester.getTopLeft(find.text('tile 5: 1')),
        Offset(resize ? 200 : 400, 110),
      );
      await tester.tap(find.text('tile 5: 1'));
      await tester.pump();
      expect(find.text('tile 5: 2'), findsOneWidget);
      expect(attachments, isEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });
}
