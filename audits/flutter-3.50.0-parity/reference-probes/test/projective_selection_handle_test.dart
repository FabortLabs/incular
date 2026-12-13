import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Long press attaches both selection handles to a projected line',
    (WidgetTester tester) async {
      const label = 'abcdefghij';
      final perspective = ValueNotifier<double>(0.01);
      addTearDown(perspective.dispose);
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xffffffff),
          onGenerateRoute: (_) => PageRouteBuilder<void>(
            pageBuilder: (_, _, _) => SelectableRegion(
              selectionControls: _EdgeHandles(),
              contextMenuBuilder: (_, _) => const SizedBox.shrink(),
              child: Align(
                alignment: Alignment.topLeft,
                child: ValueListenableBuilder<double>(
                  valueListenable: perspective,
                  builder: (_, coefficient, text) => Transform(
                    transform: Matrix4.identity()..setEntry(3, 1, coefficient),
                    child: text,
                  ),
                  child: const Text(
                    label,
                    style: TextStyle(fontFamily: 'Ahem', fontSize: 14),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final text = find.text(label);
      final paragraph = tester.renderObject<RenderParagraph>(
        find.descendant(of: text, matching: find.byType(RichText)),
      );
      final gesture = await tester.startGesture(
        paragraph.localToGlobal(const Offset(70, 7)),
      );
      addTearDown(gesture.removePointer);
      await tester.pump(const Duration(milliseconds: 500));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(paragraph.selections, [
        const TextSelection(baseOffset: 0, extentOffset: 10),
      ]);
      final left = find.byKey(const ValueKey(TextSelectionHandleType.left));
      final right = find.byKey(const ValueKey(TextSelectionHandleType.right));
      final leftElement = tester.element(left);
      final rightElement = tester.element(right);
      for (final coefficient in <double>[0.01, 0, -0.01, 0.01]) {
        perspective.value = coefficient;
        await tester.pump();
        final start = tester.getTopLeft(left);
        final end = tester.getTopLeft(right);
        final divisor = 1 + 14 * coefficient;
        expect(start.dx, closeTo(0, 0.001));
        expect(start.dy, closeTo(14 / divisor, 0.001));
        expect(end.dx, closeTo(140 / divisor, 0.001));
        expect(end.dy, closeTo(14 / divisor, 0.001));
        expect(tester.element(left), same(leftElement));
        expect(tester.element(right), same(rightElement));
        expect(paragraph.selections, [
          const TextSelection(baseOffset: 0, extentOffset: 10),
        ]);
      }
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
