import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (name, perspective, text, base, extent, x, bottom) in [
    ('flat selected range', 0.0, 'abcdefghij', 2, 8, 110.0, 54.0),
    (
      'projected selected range',
      0.01,
      'abcdefghij',
      2,
      8,
      110.0,
      40.0 + 14.0 / 1.14,
    ),
    (
      'projected collapsed caret',
      0.01,
      'abcdefghij',
      5,
      5,
      110.0,
      40.0 + 14.0 / 1.14,
    ),
    ('multiline selected range', 0.0, 'abcde\nfghij', 2, 8, 240.0, 68.0),
  ]) {
    testWidgets('Editable menu anchors for a $name', (tester) async {
      final controller = TextEditingController(text: text);
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      TextSelectionToolbarAnchors? shown;
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xffffffff),
          onGenerateRoute: (_) => PageRouteBuilder<void>(
            pageBuilder: (_, _, _) => Align(
              alignment: Alignment.topLeft,
              child: Padding(
                padding: const EdgeInsets.only(left: 40, top: 40),
                child: Transform(
                  transform: Matrix4.identity()..setEntry(3, 1, perspective),
                  child: SizedBox(
                    width: 400,
                    child: EditableText(
                      controller: controller,
                      focusNode: focus,
                      maxLines: text.contains('\n') ? null : 1,
                      style: const TextStyle(fontFamily: 'Ahem', fontSize: 14),
                      cursorColor: const Color(0xFF000000),
                      backgroundCursorColor: const Color(0xFFFFFFFF),
                      contextMenuBuilder: (_, state) {
                        shown = state.contextMenuAnchors;
                        return const SizedBox.square(
                          key: ValueKey('neutral toolbar marker'),
                          dimension: 20,
                        );
                      },
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.showKeyboard(find.byType(EditableText));
      final state = tester.state<EditableTextState>(find.byType(EditableText));
      state.userUpdateTextEditingValue(
        controller.value.copyWith(
          selection: TextSelection(baseOffset: base, extentOffset: extent),
        ),
        SelectionChangedCause.longPress,
      );
      await tester.pump();
      expect(state.showToolbar(), isTrue);
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('neutral toolbar marker')),
        findsOneWidget,
      );
      expect(shown!.primaryAnchor.dx, closeTo(x, 0.001));
      expect(shown!.primaryAnchor.dy, closeTo(40, 0.001));
      expect(shown!.secondaryAnchor!.dx, closeTo(x, 0.001));
      expect(shown!.secondaryAnchor!.dy, closeTo(bottom, 0.001));
      expect(focus.hasPrimaryFocus, isTrue);
    }, variant: TargetPlatformVariant.only(TargetPlatform.android));
  }
}
