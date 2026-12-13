import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _PlainHandles extends TextSelectionControls {
  @override
  Offset getHandleAnchor(TextSelectionHandleType type, double textLineHeight) =>
      Offset.zero;

  @override
  Size getHandleSize(double textLineHeight) => Size.zero;

  @override
  Widget buildHandle(
    BuildContext context,
    TextSelectionHandleType type,
    double textLineHeight, [
    VoidCallback? onTap,
  ]) => const SizedBox.shrink();

  @override
  Widget buildToolbar(
    BuildContext context,
    Rect globalEditableRegion,
    double textLineHeight,
    Offset selectionMidpoint,
    List<TextSelectionPoint> endpoints,
    TextSelectionDelegate delegate,
    ValueListenable<ClipboardStatus>? clipboardStatus,
    Offset? lastSecondaryTapDownPosition,
  ) => const SizedBox.shrink();
}

void main() {
  testWidgets('a moving selection region keeps its local keyboard column', (
    tester,
  ) async {
    const text = 'abcdefghi\njklmnopqr\nstuvwxyz0';
    final shift = ValueNotifier<double>(0);
    final focus = FocusNode();
    addTearDown(shift.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xffffffff),
        onGenerateRoute: (_) => PageRouteBuilder<void>(
          pageBuilder: (_, _, _) => Align(
            alignment: Alignment.topLeft,
            child: ValueListenableBuilder<double>(
              valueListenable: shift,
              builder: (_, x, child) =>
                  Transform.translate(offset: Offset(x, 0), child: child),
              child: SelectableRegion(
                focusNode: focus,
                selectionControls: _PlainHandles(),
                child: const Text(text, style: TextStyle(fontSize: 14)),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final node = tester.renderObject<RenderParagraph>(
      find.descendant(of: find.text(text), matching: find.byType(RichText)),
    );
    final start = node.localToGlobal(const Offset(14, 7));
    final end = node.localToGlobal(const Offset(42, 7));
    final pointer = await tester.startGesture(
      start,
      kind: PointerDeviceKind.mouse,
    );
    addTearDown(pointer.removePointer);
    await pointer.moveTo(end);
    await pointer.up();
    await tester.pumpAndSettle();
    expect(focus.hasFocus, isTrue);
    expect(
      node.selections.single,
      const TextSelection(baseOffset: 1, extentOffset: 3),
    );
    Future<void> down() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.pump();
    }

    await down();
    expect(
      node.selections.single,
      const TextSelection(baseOffset: 1, extentOffset: 13),
    );
    shift.value = 28;
    await tester.pump();
    expect(
      tester.renderObject<RenderParagraph>(
        find.descendant(of: find.text(text), matching: find.byType(RichText)),
      ),
      same(node),
    );
    await down();
    expect(
      node.selections.single,
      const TextSelection(baseOffset: 1, extentOffset: 23),
    );
  }, variant: const TargetPlatformVariant({TargetPlatform.linux}));
}
