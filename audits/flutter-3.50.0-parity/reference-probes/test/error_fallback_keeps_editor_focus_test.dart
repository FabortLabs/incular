import 'package:flutter/foundation.dart';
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
  testWidgets(
    'an editor removed by its own builder failure retires the old text client',
    (WidgetTester tester) async {
      final focus = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(focus.dispose);
      addTearDown(text.dispose);
      const key = ValueKey<String>('editor inside fallible builder');
      Widget scene(bool failing) => TestWidgetsApp(
        home: Builder(
          builder: (_) {
            if (failing) {
              throw StateError('editor builder failed');
            }
            return EditableText(
              key: key,
              controller: text,
              focusNode: focus,
              style: const TextStyle(color: Color(0xff000000)),
              cursorColor: const Color(0xff000000),
              backgroundCursorColor: const Color(0xff888888),
            );
          },
        ),
      );
      int client() =>
          (tester.testTextInput.log
                      .lastWhere((call) => call.method == 'TextInput.setClient')
                      .arguments
                  as List<Object?>)[0]!
              as int;
      await tester.pumpWidget(scene(false));
      await tester.showKeyboard(find.byKey(key));
      await tester.pump();
      final original = tester.element(find.byKey(key));
      expect(focus.hasPrimaryFocus, true);
      final oldClient = client();
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: 'draftあ',
          selection: TextSelection.collapsed(offset: 6),
          composing: TextRange(start: 5, end: 6),
        ),
      );
      await tester.pump();
      expect(text.value.composing, const TextRange(start: 5, end: 6));

      Future<void> sendOldEdit() async {
        await TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .handlePlatformMessage(
              SystemChannels.textInput.name,
              const JSONMethodCodec().encodeMethodCall(
                MethodCall('TextInputClient.updateEditingState', <Object?>[
                  oldClient,
                  const TextEditingValue(
                    text: 'stale',
                    selection: TextSelection.collapsed(offset: 5),
                  ).toJSON(),
                ]),
              ),
              (_) {},
            );
      }

      await tester.pumpWidget(scene(true));
      expect(tester.takeException(), isA<StateError>());
      expect(find.byKey(key), findsNothing);
      expect(find.byType(ErrorWidget), findsOneWidget);
      expect(focus.hasPrimaryFocus, false);
      expect(tester.testTextInput.hasAnyClients, false);
      expect(
        tester.testTextInput.log.any(
          (call) => call.method == 'TextInput.clearClient',
        ),
        true,
      );
      await sendOldEdit();
      expect(text.text, 'draftあ');
      expect(text.value.composing, const TextRange(start: 5, end: 6));

      await tester.pumpWidget(scene(false));
      expect(find.byType(ErrorWidget), findsNothing);
      expect(tester.element(find.byKey(key)), isNot(same(original)));
      expect(focus.hasPrimaryFocus, false);
      await tester.showKeyboard(find.byKey(key));
      await tester.pump();
      expect(focus.hasPrimaryFocus, true);
      expect(client(), isNot(oldClient));
      await sendOldEdit();
      expect(text.text, 'draftあ');
      expect(text.value.composing, const TextRange(start: 5, end: 6));
      await tester.tapAt(
        tester.getTopLeft(find.byKey(key)) + const Offset(20, 15),
      );
      await tester.pump();
      expect(text.value.composing, TextRange.empty);
      expect(text.text, 'draftあ');
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );
  testWidgets(
    'a failed focus listener does not interrupt the next listener or the keyboard',
    (tester) async {
      final scope = FocusNode();
      final field = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(scope.dispose);
      addTearDown(field.dispose);
      addTearDown(text.dispose);
      await tester.pumpWidget(
        TestWidgetsApp(
          home: Focus(
            focusNode: scope,
            onFocusChange: (focused) {
              if (focused) throw StateError('focus listener failed');
            },
            child: EditableText(
              controller: text,
              focusNode: field,
              style: const TextStyle(color: Color(0xff000000)),
              cursorColor: const Color(0xff000000),
              backgroundCursorColor: const Color(0xff888888),
            ),
          ),
        ),
      );
      final later = <bool>[];
      scope.addListener(() => later.add(scope.hasFocus));
      await tester.tap(find.byType(EditableText));
      await tester.pump();
      final error = tester.takeException();
      expect(
        error,
        isA<StateError>().having(
          (e) => e.message,
          'message',
          'focus listener failed',
        ),
      );
      expect(later, contains(true));
      expect(field.hasPrimaryFocus, true);
      expect(scope.hasFocus, true);
      expect(tester.testTextInput.hasAnyClients, true);
      tester.testTextInput.enterText('draft!');
      await tester.pump();
      expect(text.text, 'draft!');
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'a failed primary-focus manager listener still reports the settled focus',
    (tester) async {
      final manager = FocusManager.instance;
      final focus = FocusNode();
      final text = TextEditingController(text: 'draft');
      addTearDown(focus.dispose);
      addTearDown(text.dispose);
      await tester.pumpWidget(
        TestWidgetsApp(
          home: EditableText(
            controller: text,
            focusNode: focus,
            style: const TextStyle(color: Color(0xff000000)),
            cursorColor: const Color(0xff000000),
            backgroundCursorColor: const Color(0xff888888),
          ),
        ),
      );
      void bad() {
        if (manager.primaryFocus == focus)
          throw StateError('manager listener failed');
      }

      final observed = <FocusNode?>[];
      void good() => observed.add(manager.primaryFocus);
      manager.addListener(bad);
      manager.addListener(good);
      addTearDown(() {
        manager.removeListener(bad);
        manager.removeListener(good);
      });

      await tester.tap(find.byType(EditableText));
      await tester.pump();
      final error = tester.takeException();
      expect(
        error,
        isA<StateError>().having(
          (e) => e.message,
          'message',
          'manager listener failed',
        ),
      );
      expect(manager.primaryFocus, same(focus));
      expect(observed, contains(focus));
      expect(tester.testTextInput.hasAnyClients, true);
    },
  );
}
