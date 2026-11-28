import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'editable leader links rebind, clear, and follow the paint offset',
    (tester) async {
      final key = GlobalKey();
      final first = [LayerLink(), LayerLink()];
      final replacement = [LayerLink(), LayerLink()];
      Future<RenderEditable> update(
        List<LayerLink> links,
        TextSelection selection,
      ) async {
        await tester.pumpWidget(
          Align(
            alignment: Alignment.topLeft,
            child: Padding(
              padding: const EdgeInsets.only(left: 100, top: 200),
              child: _RawEditor(key: key, links: links, selection: selection),
            ),
          ),
        );
        return tester.renderObject<RenderEditable>(find.byKey(key));
      }

      List<Offset?> positions(List<LayerLink> links) =>
          links.map((link) => link.leader?.offset).toList();
      final render = await update(
        first,
        const TextSelection.collapsed(offset: -1),
      );
      expect(positions(first), [null, null]);
      const backward = TextSelection(baseOffset: 4, extentOffset: 1);
      expect(await update(first, backward), same(render));
      final range = [
        offsetMoreOrLessEquals(const Offset(120, 220), epsilon: 0.001),
        offsetMoreOrLessEquals(const Offset(180, 220), epsilon: 0.001),
      ];
      expect(positions(first), range);

      expect(await update(replacement, backward), same(render));
      expect(positions(first), [null, null]);
      expect(positions(replacement), range);

      await update(replacement, const TextSelection.collapsed(offset: -1));
      expect(positions(replacement), [null, null]);

      await update(replacement, const TextSelection.collapsed(offset: 0));
      final caret = offsetMoreOrLessEquals(
        const Offset(100, 220),
        epsilon: 0.001,
      );
      expect(positions(replacement), [caret, caret]);
    },
  );
}

class _RawEditor extends LeafRenderObjectWidget {
  const _RawEditor({super.key, required this.links, required this.selection});

  final List<LayerLink> links;
  final TextSelection selection;

  @override
  RenderEditable createRenderObject(BuildContext context) => RenderEditable(
    text: const TextSpan(
      text: 'text',
      style: TextStyle(fontFamily: 'Ahem', fontSize: 20, height: 1),
    ),
    textDirection: TextDirection.ltr,
    offset: ViewportOffset.zero(),
    textSelectionDelegate: _Delegate(),
    selection: selection,
    startHandleLayerLink: links[0],
    endHandleLayerLink: links[1],
  );

  @override
  void updateRenderObject(BuildContext context, RenderEditable renderObject) {
    renderObject
      ..selection = selection
      ..startHandleLayerLink = links[0]
      ..endHandleLayerLink = links[1];
  }
}

class _Delegate with TextSelectionDelegate {
  @override
  TextEditingValue textEditingValue = const TextEditingValue(text: 'text');

  @override
  void hideToolbar([bool hideHandles = true]) {}

  @override
  void userUpdateTextEditingValue(
    TextEditingValue value,
    SelectionChangedCause cause,
  ) {}

  @override
  void bringIntoView(TextPosition position) {}

  @override
  void cutSelection(SelectionChangedCause cause) {}

  @override
  Future<void> pasteText(SelectionChangedCause cause) async {}

  @override
  void selectAll(SelectionChangedCause cause) {}

  @override
  void copySelection(SelectionChangedCause cause) {}
}
