import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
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
    'holding within selected text preserves the range; clearing enables word selection',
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
      final label = find.text('Hello world');
      final area = tester.getRect(label);
      final point = Offset(area.left + area.width / 5, area.center.dy);
      final paragraph = tester.renderObject<RenderParagraph>(
        find.descendant(of: label, matching: find.byType(RichText)),
      );
      region.currentState!.selectAll(SelectionChangedCause.keyboard);
      expect(changes, <String?>['Hello world']);
      changes.clear();
      final first = await tester.startGesture(
        point,
        kind: PointerDeviceKind.touch,
      );
      addTearDown(first.removePointer);
      await tester.pump(const Duration(milliseconds: 501));
      expect(paragraph.selections, const <TextSelection>[
        TextSelection(baseOffset: 0, extentOffset: 11),
      ]);
      expect(changes, isEmpty);
      await first.moveTo(Offset(area.left + area.width / 10, area.center.dy));
      expect(paragraph.selections, const <TextSelection>[
        TextSelection(baseOffset: 0, extentOffset: 5),
      ]);
      expect(changes, <String?>['Hello']);
      await first.up();
      await tester.pump(const Duration(milliseconds: 400));
      changes.clear();

      region.currentState!.clearSelection();
      expect(changes, <String?>[null]);
      changes.clear();
      final second = await tester.startGesture(
        point,
        kind: PointerDeviceKind.touch,
      );
      addTearDown(second.removePointer);
      await tester.pump(const Duration(milliseconds: 501));
      expect(changes, <String?>['Hello']);
      await second.up();
    },
    variant: const TargetPlatformVariant({TargetPlatform.android}),
  );
  testWidgets(
    'moving the end of a held selection keeps its earlier paragraph',
    (WidgetTester tester) async {
      final region = GlobalKey<SelectableRegionState>();
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xffffffff),
          onGenerateRoute: (_) => PageRouteBuilder<void>(
            pageBuilder: (_, _, _) => Center(
              child: SelectableRegion(
                key: region,
                selectionControls: _PlainHandles(),
                child: const Column(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Text('first line', style: TextStyle(fontSize: 30)),
                    Text('Happy world', style: TextStyle(fontSize: 30)),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      RenderParagraph paragraph(String text) =>
          tester.renderObject<RenderParagraph>(
            find.descendant(
              of: find.text(text),
              matching: find.byType(RichText),
            ),
          );
      final area = tester.getRect(find.text('Happy world'));
      final point = Offset(area.left + area.width / 5, area.center.dy);
      const wholeFirst = TextSelection(baseOffset: 0, extentOffset: 10);
      const wholeSecond = TextSelection(baseOffset: 0, extentOffset: 11);
      region.currentState!.selectAll(SelectionChangedCause.keyboard);
      expect(paragraph('first line').selections, <TextSelection>[wholeFirst]);
      expect(paragraph('Happy world').selections, <TextSelection>[wholeSecond]);
      final gesture = await tester.startGesture(
        point,
        kind: PointerDeviceKind.touch,
      );
      addTearDown(gesture.removePointer);
      await tester.pump(const Duration(milliseconds: 501));
      expect(paragraph('first line').selections, <TextSelection>[wholeFirst]);
      expect(paragraph('Happy world').selections, <TextSelection>[wholeSecond]);
      await gesture.moveTo(Offset(area.left + area.width / 10, area.center.dy));
      expect(paragraph('first line').selections, <TextSelection>[wholeFirst]);
      expect(paragraph('Happy world').selections, const <TextSelection>[
        TextSelection(baseOffset: 0, extentOffset: 5),
      ]);
      await gesture.up();
    },
    variant: const TargetPlatformVariant({TargetPlatform.android}),
  );
}
