import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _PlainHandles extends TextSelectionControls {
  @override
  bool canCut(TextSelectionDelegate delegate) => false;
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
  testWidgets('canceling the mouse stops edge scroll and clears the range', (
    WidgetTester tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final changes = <String?>[];
    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xffffffff),
        onGenerateRoute: (_) => PageRouteBuilder<void>(
          pageBuilder: (_, _, _) => ScrollConfiguration(
            behavior: const ScrollBehavior(),
            child: SelectableRegion(
              selectionControls: _PlainHandles(),
              onSelectionChanged: (content) => changes.add(content?.plainText),
              child: ListView.builder(
                controller: controller,
                itemCount: 100,
                itemExtent: 48,
                itemBuilder: (_, index) =>
                    Text('Item $index', style: const TextStyle(fontSize: 20)),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final first = tester.getTopLeft(find.text('Item 0'));
    final gesture = await tester.startGesture(
      first + const Offset(41, 10),
      kind: PointerDeviceKind.mouse,
    );
    addTearDown(gesture.removePointer);
    await tester.pump();
    final rect = tester.getRect(find.byType(ListView));
    final outside = Offset(rect.center.dx, rect.bottom + 20);
    await gesture.moveTo(outside);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    final before = controller.offset;
    final selected = changes.last;
    expect(before, inExclusiveRange(0, controller.position.maxScrollExtent));
    expect(selected, startsWith('em 0'));
    changes.clear();
    await gesture.cancel();
    await tester.pumpAndSettle(
      const Duration(milliseconds: 33),
      EnginePhase.sendSemanticsUpdate,
      const Duration(seconds: 2),
    );
    final stopped = controller.offset;
    expect(stopped - before, inInclusiveRange(0, 20));
    expect(changes, <String?>[null]);
    changes.clear();
    await tester.pump(const Duration(milliseconds: 100));
    await tester.pump(const Duration(milliseconds: 300));
    expect(controller.offset, stopped);
    expect(changes, isEmpty);

    // A new mouse contact can establish a collapsed range normally.
    final next = tester.getTopLeft(find.text('Item 4')) + const Offset(41, 10);
    await gesture.down(next);
    await gesture.up();
    await tester.pump();
    expect(changes, <String?>['']);
    expect(controller.offset, stopped);
  }, variant: const TargetPlatformVariant({TargetPlatform.linux}));
  testWidgets('canceling a touch long press keeps its selected word', (
    WidgetTester tester,
  ) async {
    final changes = <String?>[];
    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xffffffff),
        onGenerateRoute: (_) => PageRouteBuilder<void>(
          pageBuilder: (_, _, _) => Align(
            alignment: Alignment.topLeft,
            child: SelectableRegion(
              selectionControls: _PlainHandles(),
              onSelectionChanged: (content) => changes.add(content?.plainText),
              child: const Text('Item zero', style: TextStyle(fontSize: 20)),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final gesture = await tester.startGesture(
      tester.getTopLeft(find.text('Item zero')) + const Offset(41, 10),
    );
    await tester.pump(const Duration(milliseconds: 500));
    expect(changes.last, 'Item');
    changes.clear();
    await gesture.cancel();
    await tester.pump(const Duration(milliseconds: 400));
    expect(changes, isEmpty);
  }, variant: const TargetPlatformVariant({TargetPlatform.android}));
}
