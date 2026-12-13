import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a covered editor accepts a host focus request', (tester) async {
    final controller = TextEditingController();
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    final navigation = GlobalKey<NavigatorState>();
    final editorKey = GlobalKey<EditableTextState>();
    await tester.pumpWidget(
      TestWidgetsApp(
        navigatorKey: navigation,
        home: EditableText(
          key: editorKey,
          controller: controller,
          focusNode: focus,
          style: const TextStyle(fontSize: 14),
          cursorColor: const Color(0xffeeeeee),
          backgroundCursorColor: const Color(0xff333333),
          autofocus: true,
        ),
      ),
    );
    await tester.pumpAndSettle();
    final state = editorKey.currentState!;
    final NavigatorState navigator = navigation.currentState!;
    expect(focus.hasFocus, isTrue);
    state.connectionClosed();
    await tester.pumpAndSettle();
    expect(focus.hasFocus, isFalse);

    unawaited(
      navigator.push<void>(
        PageRouteBuilder<void>(
          transitionDuration: Duration.zero,
          reverseTransitionDuration: Duration.zero,
          pageBuilder: (_, _, _) =>
              const SizedBox.expand(child: ColoredBox(color: Color(0xff0000ff))),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(editorKey.currentState, same(state));
    expect(ModalRoute.of(state.context)!.isCurrent, isFalse);
    expect(state.onFocusReceived(), isTrue);
    await tester.pump();
    expect(focus.hasPrimaryFocus, isTrue);
    expect(navigator.canPop(), isTrue);
    expect(ModalRoute.of(state.context)!.isCurrent, isFalse);
    expect(tester.testTextInput.hasAnyClients, isTrue);

    navigator.pop();
    await tester.pumpAndSettle();
    expect(ModalRoute.of(state.context)!.isCurrent, isTrue);
    expect(focus.hasPrimaryFocus, isTrue);
    expect(state.onFocusReceived(), isFalse);
  });
}
