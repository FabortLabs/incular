// Authored probe: restoration persists committed text, not transient editing ranges.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const editorKey = ValueKey<String>('editor');

class Editor extends StatefulWidget {
  const Editor({super.key});

  @override
  State<Editor> createState() => EditorState();
}

class EditorState extends State<Editor> with RestorationMixin {
  final property = RestorableTextEditingController.fromValue(
    const TextEditingValue(
      text: 'hello',
      selection: TextSelection(baseOffset: 1, extentOffset: 3),
      composing: TextRange(start: 1, end: 3),
    ),
  );

  @override
  String get restorationId => 'field';

  @override
  void restoreState(RestorationBucket? oldBucket, bool initialRestore) {
    registerForRestoration(property, 'text');
  }

  void edit(VoidCallback change) => setState(change);

  @override
  Widget build(BuildContext context) =>
      Text(property.value.text, textDirection: TextDirection.ltr);

  @override
  void dispose() {
    property.dispose();
    super.dispose();
  }
}

void main() {
  testWidgets('text restores without the old selection or composing range', (
    tester,
  ) async {
    await tester.pumpWidget(
      const RootRestorationScope(
        restorationId: 'screen',
        child: Editor(key: editorKey),
      ),
    );
    final editor = tester.state<EditorState>(find.byKey(editorKey));
    final original = editor.property.value;
    expect(
      original.value.selection,
      const TextSelection(baseOffset: 1, extentOffset: 3),
    );
    expect(original.value.composing, const TextRange(start: 1, end: 3));

    editor.edit(() {
      original.value = const TextEditingValue(
        text: 'café 🌲',
        selection: TextSelection(baseOffset: 1, extentOffset: 4),
        composing: TextRange(start: 1, end: 4),
      );
    });
    await tester.pump();
    expect(find.text('café 🌲'), findsOneWidget);
    final saved = await tester.getRestorationData();

    editor.edit(() => original.text = 'unsaved later edit');
    await tester.pump();
    await tester.restoreFrom(saved);
    final retained = tester.state<EditorState>(find.byKey(editorKey));
    final restored = retained.property.value;
    expect(retained, same(editor));
    expect(restored, isNot(same(original)));
    expect(restored.text, 'café 🌲');
    expect(restored.value.selection, const TextSelection.collapsed(offset: -1));
    expect(restored.value.composing, TextRange.empty);

    await tester.restartAndRestore();
    final relaunched = tester.state<EditorState>(find.byKey(editorKey));
    expect(relaunched, isNot(same(editor)));
    expect(relaunched.property.value.text, 'café 🌲');
    expect(
      relaunched.property.value.value.selection,
      const TextSelection.collapsed(offset: -1),
    );
    expect(relaunched.property.value.value.composing, TextRange.empty);

    await tester.restoreFrom(TestRestorationData.empty);
    final reset = tester.state<EditorState>(find.byKey(editorKey));
    expect(reset, same(relaunched));
    expect(reset.property.value.text, 'hello');
    expect(
      reset.property.value.value.selection,
      const TextSelection(baseOffset: 1, extentOffset: 3),
    );
    expect(
      reset.property.value.value.composing,
      const TextRange(start: 1, end: 3),
    );
  });
}
