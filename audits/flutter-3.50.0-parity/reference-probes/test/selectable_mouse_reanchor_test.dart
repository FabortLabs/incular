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
  testWidgets(
    'desktop mouse reanchor reports clear before the new caret; Android waits for up',
    (WidgetTester tester) async {
      final changes = <String?>[];
      final region = GlobalKey<SelectableRegionState>();
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xffffffff),
          onGenerateRoute: (_) => PageRouteBuilder<void>(
            pageBuilder: (_, _, _) => Center(
              child: SelectableRegion(
                key: region,
                selectionControls: _PlainHandles(),
                onSelectionChanged: (SelectedContent? value) =>
                    changes.add(value?.plainText),
                child: const Text(
                  'Hello world',
                  style: TextStyle(fontSize: 30),
                ),
              ),
            ),
          ),
        ),
      );
      final at = tester.getCenter(find.text('Hello world'));
      final desktop = defaultTargetPlatform == TargetPlatform.linux;
      region.currentState!.selectAll(SelectionChangedCause.keyboard);
      expect(changes, <String?>['Hello world']);
      changes.clear();
      final gesture = await tester.startGesture(
        at,
        kind: PointerDeviceKind.mouse,
      );
      addTearDown(gesture.removePointer);
      await tester.pump();
      expect(changes, desktop ? <String?>[null, ''] : <String?>[]);
      await gesture.up();
      await tester.pump(const Duration(milliseconds: 400));
      expect(changes, desktop ? <String?>[null, ''] : <String?>['']);

      if (desktop) {
        region.currentState!.selectAll(SelectionChangedCause.keyboard);
        expect(changes.last, 'Hello world');
        changes.clear();
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await gesture.down(at);
        await gesture.up();
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        expect(changes, hasLength(1));
        expect(changes.single, isNotEmpty);
        expect('Hello world'.startsWith(changes.single!), isTrue);
      }
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.linux,
      TargetPlatform.android,
    }),
  );
}
