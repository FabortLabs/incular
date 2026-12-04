import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final collapsed in <bool>[false, true]) {
    testWidgets(
      collapsed
          ? 'A collapsed editable handle stays on the projected line endpoint'
          : 'Editable selection handles stay on the projected glyph endpoints',
      (tester) async {
        final controller = TextEditingController.fromValue(
          const TextEditingValue(
            text: 'abcdefghij',
            selection: TextSelection.collapsed(offset: 0),
          ),
        );
        final focus = FocusNode();
        final perspective = ValueNotifier<double>(collapsed ? -0.01 : 0.01);
        addTearDown(perspective.dispose);
        addTearDown(controller.dispose);
        addTearDown(focus.dispose);
        await tester.pumpWidget(
          WidgetsApp(
            color: const Color(0xffffffff),
            onGenerateRoute: (_) => PageRouteBuilder<void>(
              pageBuilder: (_, _, _) => Align(
                alignment: Alignment.topLeft,
                child: ValueListenableBuilder<double>(
                  valueListenable: perspective,
                  builder: (_, coefficient, editor) => Transform(
                    transform: Matrix4.identity()..setEntry(3, 1, coefficient),
                    child: editor,
                  ),
                  child: SizedBox(
                    width: 400,
                    child: EditableText(
                      controller: controller,
                      focusNode: focus,
                      selectionControls: _Handles(),
                      showSelectionHandles: true,
                      style: const TextStyle(fontFamily: 'Ahem', fontSize: 14),
                      cursorColor: const Color(0xFF000000),
                      backgroundCursorColor: const Color(0xFFFFFFFF),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.showKeyboard(find.byType(EditableText));
        final editor = tester.state<EditableTextState>(
          find.byType(EditableText),
        );
        editor.userUpdateTextEditingValue(
          controller.value.copyWith(
            selection: collapsed
                ? const TextSelection.collapsed(offset: 5)
                : const TextSelection(baseOffset: 2, extentOffset: 8),
          ),
          SelectionChangedCause.longPress,
        );
        await tester.pump();
        editor.selectionOverlay!.showHandles();
        await tester.pumpAndSettle();
        if (collapsed) {
          final tip = tester.getTopLeft(
            find.byKey(const ValueKey(TextSelectionHandleType.collapsed)),
          );
          expect(tip.dx, closeTo(70 / 0.86, 0.001));
          expect(tip.dy, closeTo(14 / 0.86, 0.001));
          expect(
            find.byKey(const ValueKey(TextSelectionHandleType.right)),
            findsNothing,
          );
        } else {
          const startKey = ValueKey(TextSelectionHandleType.left);
          const endKey = ValueKey(TextSelectionHandleType.right);
          final mountedStart = tester.element(find.byKey(startKey));
          final mountedEnd = tester.element(find.byKey(endKey));
          for (final coefficient in <double>[0.01, 0, -0.01, 0.01]) {
            perspective.value = coefficient;
            await tester.pump();
            final start = tester.getTopLeft(find.byKey(startKey));
            final end = tester.getTopLeft(find.byKey(endKey));
            final divisor = 1 + 14 * coefficient;
            expect(start.dx, closeTo(28 / divisor, 0.001));
            expect(start.dy, closeTo(14 / divisor, 0.001));
            expect(end.dx, closeTo(112 / divisor, 0.001));
            expect(end.dy, closeTo(14 / divisor, 0.001));
            expect(tester.element(find.byKey(startKey)), same(mountedStart));
            expect(tester.element(find.byKey(endKey)), same(mountedEnd));
          }
        }
        expect(focus.hasPrimaryFocus, isTrue);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.android),
    );
  }
}

class _Handles extends TextSelectionControls with TextSelectionHandleControls {
  @override
  Offset getHandleAnchor(TextSelectionHandleType type, double height) =>
      Offset.zero;

  @override
  Size getHandleSize(double height) => const Size.square(20);

  @override
  Widget buildHandle(
    BuildContext context,
    TextSelectionHandleType type,
    double height, [
    VoidCallback? onTap,
  ]) => SizedBox.square(dimension: 20, key: ValueKey(type));
}
