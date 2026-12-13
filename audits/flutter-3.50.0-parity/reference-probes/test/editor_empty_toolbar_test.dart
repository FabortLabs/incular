import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Handles extends TextSelectionControls with TextSelectionHandleControls {
  @override
  Widget buildHandle(
    BuildContext context,
    TextSelectionHandleType type,
    double textLineHeight, [
    VoidCallback? onTap,
  ]) => const SizedBox.shrink();

  @override
  Offset getHandleAnchor(TextSelectionHandleType type, double textLineHeight) => Offset.zero;

  @override
  Size getHandleSize(double textLineHeight) => Size.zero;
}

void main() {
  testWidgets('a generic editable toolbar opens with a focused empty caret', (tester) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.hasStrings') {
        return <String, dynamic>{'value': true};
      }
      if (call.method == 'Clipboard.getData') {
        return <String, dynamic>{'text': 'Clipboard data'};
      }
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));
    final controller = TextEditingController();
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    final key = GlobalKey<EditableTextState>();
    const toolbar = ValueKey<String>('editor toolbar');
    const paste = ValueKey<ContextMenuButtonType>(ContextMenuButtonType.paste);
    await tester.pumpWidget(
      TestWidgetsApp(
        home: EditableText(
          key: key,
          controller: controller,
          focusNode: focus,
          style: const TextStyle(fontSize: 14),
          cursorColor: const Color(0xffeeeeee),
          backgroundCursorColor: const Color(0xff333333),
          selectionControls: _Handles(),
          contextMenuBuilder: (_, state) => Column(
            key: toolbar,
            children: [
              for (final item in state.contextMenuButtonItems)
                SizedBox(key: ValueKey<ContextMenuButtonType>(item.type), width: 20, height: 10),
            ],
          ),
        ),
      ),
    );
    final state = key.currentState!;
    expect(state.showToolbar(), isFalse);
    expect(find.byKey(toolbar), findsNothing);
    state.renderEditable.selectWordsInRange(from: Offset.zero, cause: SelectionChangedCause.tap);
    await tester.pumpAndSettle();
    expect(focus.hasPrimaryFocus, isTrue);

    final empty = controller.value;
    expect(state.showToolbar(), isTrue);
    await tester.pumpAndSettle();
    expect(find.byKey(toolbar), findsOneWidget);
    expect(find.byKey(paste), findsOneWidget);
    expect(state.showToolbar(), isFalse);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byKey(toolbar), findsNothing);
    expect(focus.hasPrimaryFocus, isTrue);
    expect(controller.value, empty);

    controller.text = 'blah';
    await tester.pumpAndSettle();
    expect(state.showToolbar(), isTrue);
    await tester.pumpAndSettle();
    expect(find.byKey(paste), findsOneWidget);
    state.hideToolbar();
    await tester.pumpAndSettle();
    expect(find.byKey(toolbar), findsNothing);

    state.updateEditingValue(TextEditingValue.empty);
    await tester.pumpAndSettle();
    expect(controller.value.selection, const TextSelection.collapsed(offset: 0));
    expect(state.showToolbar(), isTrue);
    await tester.pumpAndSettle();
    expect(find.byKey(paste), findsOneWidget);
    expect(focus.hasPrimaryFocus, isTrue);
  });

  testWidgets('the editor handles dismissal before its ancestor action', (tester) async {
    final controller = TextEditingController(text: 'hello world');
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    final key = GlobalKey<EditableTextState>();
    const toolbar = ValueKey<String>('dismissible editor toolbar');
    const selection = TextSelection(baseOffset: 0, extentOffset: 5);
    var ancestorCalls = 0;
    await tester.pumpWidget(
      TestWidgetsApp(
        home: Shortcuts(
          shortcuts: const <ShortcutActivator, Intent>{
            SingleActivator(LogicalKeyboardKey.f8): DismissIntent(),
          },
          child: Actions(
            actions: <Type, Action<Intent>>{
              DismissIntent: CallbackAction<DismissIntent>(
                onInvoke: (_) {
                  ancestorCalls++;
                  return null;
                },
              ),
            },
            child: EditableText(
              key: key,
              autofocus: true,
              controller: controller,
              focusNode: focus,
              selectionControls: _Handles(),
              style: const TextStyle(fontSize: 14),
              cursorColor: const Color(0xffeeeeee),
              backgroundCursorColor: const Color(0xff333333),
              contextMenuBuilder: (_, _) => const SizedBox(key: toolbar, width: 20, height: 10),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    controller.selection = selection;
    await tester.pumpAndSettle();
    for (final dismissKey in [LogicalKeyboardKey.escape, LogicalKeyboardKey.f8]) {
      final before = ancestorCalls;
      expect(key.currentState!.showToolbar(), isTrue);
      await tester.pumpAndSettle();
      expect(find.byKey(toolbar), findsOneWidget);
      if (dismissKey == LogicalKeyboardKey.escape) {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
        await tester.pumpAndSettle();
        expect(find.byKey(toolbar), findsOneWidget);
        expect(ancestorCalls, before);
      }
      await tester.sendKeyEvent(dismissKey);
      await tester.pumpAndSettle();
      expect(find.byKey(toolbar), findsNothing);
      expect(ancestorCalls, before);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(controller.selection, selection);

      await tester.sendKeyEvent(dismissKey);
      await tester.pumpAndSettle();
      expect(ancestorCalls, before + 1);
    }
  });
}
