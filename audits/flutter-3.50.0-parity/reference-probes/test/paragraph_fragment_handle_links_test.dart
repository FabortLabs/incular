import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a faded fragment keeps its two links on visible caret endpoints',
    (tester) async {
      final registrar = _Registrar();
      final start = LayerLink();
      final end = LayerLink();
      Future<void> paragraph(String source, TextOverflow overflow) =>
          tester.pumpWidget(
            Align(
              alignment: Alignment.topLeft,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 100),
                child: RichText(
                  textDirection: TextDirection.ltr,
                  text: TextSpan(
                    text: source,
                    style: const TextStyle(
                      fontFamily: 'Ahem',
                      fontSize: 14,
                      height: 1,
                    ),
                  ),
                  maxLines: 3,
                  overflow: overflow,
                  selectionRegistrar: registrar,
                  selectionColor: const Color(0xaf6694e8),
                ),
              ),
            ),
          );

      await paragraph('a\na\na\na', TextOverflow.fade);
      final original = registrar.fragments.single;
      original.pushHandleLayers(start, end);
      original.dispatchSelectionEvent(const SelectAllSelectionEvent());
      await tester.pump();

      expect(
        start.leader?.offset,
        offsetMoreOrLessEquals(const Offset(0, 14), epsilon: 0.001),
      );
      expect(
        end.leader?.offset,
        offsetMoreOrLessEquals(const Offset(14, 42), epsilon: 0.001),
      );
      original.dispatchSelectionEvent(const ClearSelectionEvent());
      await tester.pump();
      expect(start.leader, isNull);
      expect(end.leader, isNull);

      original.dispatchSelectionEvent(const SelectAllSelectionEvent());
      await tester.pump();
      expect(start.leader, isNotNull);
      expect(end.leader, isNotNull);
      await paragraph('new source', TextOverflow.clip);
      expect(registrar.fragments.single, isNot(same(original)));
      expect(start.leader, isNull);
      expect(end.leader, isNull);
    },
  );
  testWidgets(
    'only a layout-changing span replacement retires existing links',
    (tester) async {
      final registrar = _Registrar();
      final key = GlobalKey();
      final start = LayerLink();
      final end = LayerLink();
      Future<void> paragraph(double width, double fontSize, Color color) =>
          tester.pumpWidget(
            Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: width,
                child: RichText(
                  key: key,
                  textDirection: TextDirection.ltr,
                  selectionRegistrar: registrar,
                  selectionColor: const Color(0xaf6694e8),
                  text: TextSpan(
                    children: [
                      TextSpan(
                        text: 'abc',
                        style: TextStyle(
                          fontFamily: 'Ahem',
                          fontSize: fontSize,
                          color: color,
                          height: 1,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          );
      const black = Color(0xff000000);
      const green = Color(0xff448844);
      await paragraph(100, 14, black);
      final render = tester.renderObject<RenderParagraph>(find.byKey(key));
      final first = registrar.fragments.single;
      first.pushHandleLayers(start, end);
      first.dispatchSelectionEvent(const SelectAllSelectionEvent());
      await tester.pump();
      expect(start.leader, isNotNull);
      expect(end.leader, isNotNull);

      await paragraph(100, 14, green);
      expect(registrar.fragments.single, same(first));
      expect(start.leader, isNotNull);
      expect(end.leader, isNotNull);

      await paragraph(120, 14, green);
      expect(render.size.width, 120);
      expect(registrar.fragments.single, same(first));
      expect(start.leader, isNotNull);
      expect(end.leader, isNotNull);

      await paragraph(120, 20, green);
      expect(tester.renderObject(find.byKey(key)), same(render));
      final replacement = registrar.fragments.single;
      expect(replacement, isNot(same(first)));
      expect(start.leader, isNull);
      expect(end.leader, isNull);
      replacement.dispatchSelectionEvent(const SelectAllSelectionEvent());
      await tester.pump();
      expect(start.leader, isNull);
      expect(end.leader, isNull);
    },
  );
  testWidgets('a new registrar retires the old selectable fragment and links', (
    tester,
  ) async {
    final first = _Registrar();
    final second = _Registrar();
    final paragraphKey = GlobalKey();
    Future<void> paragraph(_Registrar registrar) => tester.pumpWidget(
      Align(
        alignment: Alignment.topLeft,
        child: RichText(
          key: paragraphKey,
          textDirection: TextDirection.ltr,
          text: const TextSpan(
            text: 'abc',
            style: TextStyle(fontFamily: 'Ahem', fontSize: 14),
          ),
          selectionRegistrar: registrar,
          selectionColor: const Color(0xaf6694e8),
        ),
      ),
    );
    await paragraph(first);
    final render = tester.renderObject<RenderParagraph>(
      find.byKey(paragraphKey),
    );
    final old = first.fragments.single;
    final start = LayerLink();
    final end = LayerLink();
    old.pushHandleLayers(start, end);
    old.dispatchSelectionEvent(const SelectAllSelectionEvent());
    await tester.pump();
    expect(start.leader, isNotNull);
    expect(end.leader, isNotNull);

    await paragraph(second);
    expect(tester.renderObject(find.byKey(paragraphKey)), same(render));
    expect(first.fragments, isEmpty);
    final replacement = second.fragments.single;
    expect(replacement, isNot(same(old)));
    // Flutter replaces the fragment immediately, but a retained scene
    // can still refer to its old leaders until this paragraph repaints.
    render.markNeedsPaint();
    await tester.pump();
    expect(start.leader, isNull);
    expect(end.leader, isNull);
    replacement.dispatchSelectionEvent(const SelectAllSelectionEvent());
    await tester.pump();
    expect(start.leader, isNull);
    expect(end.leader, isNull);
  });
}

class _Registrar implements SelectionRegistrar {
  final fragments = <Selectable>[];

  @override
  void add(Selectable selectable) => fragments.add(selectable);

  @override
  void remove(Selectable selectable) => fragments.remove(selectable);
}
