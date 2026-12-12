import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart' show ScrollDirection;
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a user fling postpones handwriting bounds until idle',
    (tester) async {
      final editing = TextEditingController.fromValue(
        TextEditingValue(
          text: List<String>.generate(
            80,
            (int index) => 'Text$index',
          ).join('\n'),
          selection: const TextSelection.collapsed(offset: 0),
        ),
      );
      final focus = FocusNode();
      final scroll = ScrollController();
      addTearDown(editing.dispose);
      addTearDown(focus.dispose);
      addTearDown(scroll.dispose);
      final calls = <List<dynamic>>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.textInput,
        (MethodCall method) async {
          if (method.method == 'TextInput.setSelectionRects') {
            calls.add(method.arguments as List<dynamic>);
          }
          return null;
        },
      );

      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: SizedBox(
                width: 200,
                height: 50,
                child: EditableText(
                  controller: editing,
                  focusNode: focus,
                  scrollController: scroll,
                  maxLines: null,
                  cursorWidth: 0,
                  style: const TextStyle(),
                  cursorColor: const Color(0xff000000),
                  backgroundCursorColor: const Color(0xff000000),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.showKeyboard(find.byType(EditableText));
      await tester.pumpAndSettle();
      expect(calls, isNotEmpty);
      final initial = calls.last;
      calls.clear();

      await tester.fling(find.byType(EditableText), const Offset(0, -80), 1200);
      await tester.pump(const Duration(milliseconds: 16));
      final double firstBallisticOffset = scroll.offset;
      await tester.pump(const Duration(milliseconds: 16));
      expect(scroll.offset, greaterThan(firstBallisticOffset));
      expect(scroll.position.userScrollDirection, isNot(ScrollDirection.idle));
      expect(calls, isEmpty);

      await tester.pumpAndSettle();
      expect(scroll.position.userScrollDirection, ScrollDirection.idle);
      expect(calls, isNotEmpty);
      expect(calls.last, isNot(equals(initial)));
      expect(calls.last.first[4] as int, greaterThan(initial.first[4] as int));
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{TargetPlatform.iOS}),
  );
}
