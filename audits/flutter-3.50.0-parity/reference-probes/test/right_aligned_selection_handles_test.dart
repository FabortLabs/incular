import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Handles extends TextSelectionControls with TextSelectionHandleControls {
  @override
  Size getHandleSize(double lineHeight) => const Size(10, 10);

  @override
  Offset getHandleAnchor(TextSelectionHandleType type, double lineHeight) =>
      const Offset(5, 0);

  @override
  Widget buildHandle(
    BuildContext context,
    TextSelectionHandleType type,
    double lineHeight, [
    VoidCallback? onTap,
  ]) => SizedBox.square(dimension: 10, key: ValueKey(type));
}

void main() {
  testWidgets('right aligned editable selects the initial visible word', (
    tester,
  ) async {
    final controller = TextEditingController(text: 'XXXXX          XXXXX');
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xffffffff),
        pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
          settings: settings,
          pageBuilder: (context, _, _) => builder(context),
        ),
        home: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 100,
            child: EditableText(
              textAlign: TextAlign.right,
              style: const TextStyle(fontSize: 14, fontFamily: 'FlutterTest'),
              cursorColor: const Color(0xff000000),
              backgroundCursorColor: const Color(0xff666666),
              controller: controller,
              focusNode: focus,
              showSelectionHandles: true,
              selectionControls: _Handles(),
            ),
          ),
        ),
      ),
    );
    await tester.tapAt(const Offset(20, 10));
    final state = tester.state<EditableTextState>(find.byType(EditableText));
    state.renderEditable.selectWord(cause: SelectionChangedCause.longPress);
    await tester.pumpAndSettle();
    expect(focus.hasPrimaryFocus, isTrue);
    expect(controller.selection.baseOffset, 0);
    expect(controller.selection.extentOffset, 5);
    expect(state.selectionOverlay!.handlesAreVisible, isTrue);
    expect(state.renderEditable.selectionStartInViewport.value, isTrue);
    expect(state.renderEditable.selectionEndInViewport.value, isTrue);
    final endpoints = state.renderEditable.getEndpointsForSelection(
      controller.selection,
    );
    expect(endpoints.map((endpoint) => endpoint.point.dx), [0, 70]);
    expect(
      find.byKey(const ValueKey(TextSelectionHandleType.left)),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey(TextSelectionHandleType.right)),
      findsOneWidget,
    );
  });
}
