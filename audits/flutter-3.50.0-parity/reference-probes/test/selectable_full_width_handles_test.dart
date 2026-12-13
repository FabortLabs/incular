import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a fully selected line keeps both handles on the viewport edges',
    (WidgetTester tester) async {
      await tester.binding.setSurfaceSize(const Size(160, 200));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      const label = 'abcdefghij';
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xffffffff),
          onGenerateRoute: (_) => PageRouteBuilder<void>(
            pageBuilder: (_, _, _) => SelectableRegion(
              selectionControls: _EdgeHandles(),
              contextMenuBuilder: (_, _) => const SizedBox.shrink(),
              child: const Center(
                child: Text(
                  label,
                  style: TextStyle(fontFamily: 'Ahem', fontSize: 16),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final text = find.text(label);
      final rect = tester.getRect(text);
      expect(rect.left, 0);
      expect(rect.right, 160);
      final gesture = await tester.startGesture(rect.center);
      addTearDown(gesture.removePointer);
      await tester.pump(const Duration(milliseconds: 500));
      await gesture.up();
      await tester.pumpAndSettle();
      final paragraph = tester.renderObject<RenderParagraph>(
        find.descendant(of: text, matching: find.byType(RichText)),
      );
      expect(paragraph.selections, [
        const TextSelection(baseOffset: 0, extentOffset: 10),
      ]);
      final left = find.byKey(const ValueKey(TextSelectionHandleType.left));
      final right = find.byKey(const ValueKey(TextSelectionHandleType.right));
      expect(tester.getTopLeft(left), Offset(0, rect.bottom));
      expect(tester.getTopLeft(right), Offset(160, rect.bottom));
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );
}

class _EdgeHandles extends TextSelectionControls
    with TextSelectionHandleControls {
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
