// The tagged host receiver must use the focused editor's live group.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'mounted_autofill_test.dart' show fieldTag, fill, lastConfiguration;

Widget field(
  TextEditingController controller,
  FocusNode focus,
  String hint, {
  Key? key,
}) => SizedBox(
  height: 40,
  child: EditableText(
    key: key,
    controller: controller,
    focusNode: focus,
    autofillHints: [hint],
    style: const TextStyle(),
    cursorColor: const Color(0xff000000),
    backgroundCursorColor: const Color(0xff777777),
  ),
);

void main() {
  testWidgets(
    'Tagged autofill follows an active editor through a late keyed move',
    (WidgetTester tester) async {
      final activeKey = GlobalKey<EditableTextState>();
      final active = TextEditingController(text: 'draft');
      final a = TextEditingController(text: 'alpha');
      final b = TextEditingController(text: 'beta');
      final activeFocus = FocusNode(),
          aFocus = FocusNode(),
          bFocus = FocusNode();
      addTearDown(() {
        for (final focus in [activeFocus, aFocus, bFocus]) {
          focus.dispose();
        }
        for (final controller in [active, a, b]) {
          controller.dispose();
        }
      });
      final moving = field(active, activeFocus, 'active', key: activeKey);
      final left = field(a, aFocus, 'peer-a');
      final right = field(b, bFocus, 'peer-b');
      late StateSetter update;
      var inSecond = false;
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xff000000),
          builder: (_, _) => StatefulBuilder(
            builder: (_, setState) {
              update = setState;
              return Column(
                children: [
                  AutofillGroup(
                    child: Column(children: [left, if (!inSecond) moving]),
                  ),
                  AutofillGroup(
                    child: LayoutBuilder(
                      builder: (_, _) =>
                          Column(children: [right, if (inSecond) moving]),
                    ),
                  ),
                ],
              );
            },
          ),
        ),
      );
      bFocus.requestFocus();
      await tester.pump();
      final tagB = fieldTag(lastConfiguration(tester), 'peer-b');
      await tester.tap(find.byKey(activeKey));
      await tester.pump();
      expect(activeFocus.hasPrimaryFocus, isTrue);
      final tagA = fieldTag(lastConfiguration(tester), 'peer-a');
      final mounted = activeKey.currentState;
      final originalSelection = active.selection;
      final connectionCalls = tester.testTextInput.log;
      await fill(tester, {
        tagA: const TextEditingValue(text: 'before a'),
        tagB: const TextEditingValue(text: 'before b'),
      });
      expect(a.text, 'before a');
      expect(b.text, 'beta');
      expect(active.text, 'draft');

      connectionCalls.clear();
      update(() {});
      await tester.pump();
      expect(activeKey.currentState, same(mounted));
      expect(activeFocus.hasPrimaryFocus, isTrue);
      final stableCalls = connectionCalls.map((call) => call.method).toList();
      connectionCalls.clear();
      update(() => inSecond = true);
      await tester.pump();
      expect(activeKey.currentState, same(mounted));
      expect(activeFocus.hasPrimaryFocus, isTrue);
      final after = connectionCalls.map((call) => call.method).toList();
      expect(stableCalls, isEmpty);
      expect(after, contains('TextInput.setEditableSizeAndTransform'));
      expect(after, isNot(contains('TextInput.setClient')));
      expect(after, isNot(contains('TextInput.clearClient')));
      expect(after, isNot(contains('TextInput.show')));
      expect(after, isNot(contains('TextInput.hide')));

      await fill(tester, {
        tagA: const TextEditingValue(text: 'after a'),
        tagB: const TextEditingValue(text: 'after b'),
      });
      expect(a.text, 'before a');
      expect(b.text, 'after b');
      expect(active.text, 'draft');
      expect(active.selection, originalSelection);
      expect(activeFocus.hasPrimaryFocus, isTrue);
    },
  );
}
