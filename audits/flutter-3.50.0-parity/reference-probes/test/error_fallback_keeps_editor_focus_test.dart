import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const String failure = 'neighbor failed to build';

void main() {
  testWidgets('A normal build fallback leaves the neighboring editor focused', (
    WidgetTester tester,
  ) async {
    final FocusNode focus = FocusNode();
    final TextEditingController text = TextEditingController(text: 'draft');
    addTearDown(focus.dispose);
    addTearDown(text.dispose);
    Widget scene(bool failing) => TestWidgetsApp(
      home: Stack(
        children: <Widget>[
          Positioned(
            left: 10,
            top: 10,
            width: 200,
            height: 36,
            child: EditableText(
              key: const ValueKey<String>('draft editor'),
              controller: text,
              focusNode: focus,
              style: const TextStyle(color: Color(0xff000000)),
              cursorColor: const Color(0xff000000),
              backgroundCursorColor: const Color(0xff888888),
            ),
          ),
          Positioned(
            left: 10,
            top: 60,
            width: 200,
            height: 100,
            child: Builder(
              builder: (_) {
                if (failing) {
                  throw StateError(failure);
                }
                return const SizedBox.expand();
              },
            ),
          ),
        ],
      ),
    );
    await tester.pumpWidget(scene(false));
    final Finder editor = find.byKey(const ValueKey<String>('draft editor'));
    await tester.tap(editor);
    await tester.pump();
    final Element editorElement = tester.element(editor);
    expect(focus.hasPrimaryFocus, isTrue);
    text.selection = const TextSelection(baseOffset: 1, extentOffset: 3);
    await tester.pumpWidget(scene(true));
    expect(
      tester.takeException(),
      isA<StateError>().having(
        (StateError error) => error.message,
        'message',
        failure,
      ),
    );
    expect(find.byType(ErrorWidget), findsOneWidget);
    expect(tester.element(editor), same(editorElement));
    expect(focus.hasPrimaryFocus, isTrue);
    expect(text.selection, const TextSelection(baseOffset: 1, extentOffset: 3));

    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    expect(text.text, 'dft');
    expect(text.selection, const TextSelection.collapsed(offset: 1));
    await tester.pumpWidget(scene(false));
    expect(find.byType(ErrorWidget), findsNothing);
    expect(tester.takeException(), isNull);
    expect(tester.element(editor), same(editorElement));
    expect(focus.hasPrimaryFocus, isTrue);
    expect(text.selection, const TextSelection.collapsed(offset: 1));
  });
}
