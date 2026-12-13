import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a toolbar tap does not reach the selection handle below it', (
    WidgetTester tester,
  ) async {
    final oldPlatform = debugDefaultTargetPlatformOverride;
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    addTearDown(() => debugDefaultTargetPlatformOverride = oldPlatform);
    const text = 'How are you?';
    const label = Text(text, style: TextStyle(fontSize: 36));
    var hits = 0;
    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xffffffff),
        onGenerateRoute: (_) => PageRouteBuilder<void>(
          pageBuilder: (_, _, _) => SelectableRegion(
            selectionControls: _SquareHandles(),
            contextMenuBuilder: (_, _) => GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => hits++,
              child: const SizedBox.expand(),
            ),
            child: const Center(child: label),
          ),
        ),
      ),
    );
    final origin = tester.getTopLeft(find.text(text));
    final pointer = await tester.startGesture(origin + const Offset(12, 14));
    addTearDown(pointer.removePointer);
    await tester.pump(const Duration(milliseconds: 500));
    await pointer.up();
    await tester.pumpAndSettle();
    final paragraph = tester.renderObject<RenderParagraph>(
      find.descendant(of: find.text(text), matching: find.byType(RichText)),
    );
    expect(paragraph.selections, hasLength(1));
    final before = paragraph.selections.single;
    expect(before.isCollapsed, isFalse);
    final leftHandle = find.byKey(const ValueKey(TextSelectionHandleType.left));
    expect(leftHandle, findsOneWidget);
    await tester.tapAt(tester.getCenter(leftHandle));
    await tester.pumpAndSettle();
    expect(hits, 1);
    expect(paragraph.selections, [before]);
  });
}

class _SquareHandles extends TextSelectionControls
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
