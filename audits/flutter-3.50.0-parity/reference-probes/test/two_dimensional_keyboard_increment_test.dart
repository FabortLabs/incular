import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'two-dimensional keyboard increments read the live inner position',
    (WidgetTester tester) async {
      final horizontal = ScrollController();
      final vertical = ScrollController();
      final cell = FocusNode();
      final calls = <(ScrollIncrementType, AxisDirection, double, double)>[];
      addTearDown(horizontal.dispose);
      addTearDown(vertical.dispose);
      addTearDown(cell.dispose);
      Future<void> build(double? increment) async {
        await tester.pumpWidget(
          MediaQuery(
            data: const MediaQueryData(size: Size(800, 600)),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: Shortcuts(
                shortcuts: const <ShortcutActivator, Intent>{
                  SingleActivator(LogicalKeyboardKey.arrowRight): ScrollIntent(
                    direction: AxisDirection.right,
                  ),
                  SingleActivator(LogicalKeyboardKey.pageDown): ScrollIntent(
                    direction: AxisDirection.down,
                    type: ScrollIncrementType.page,
                  ),
                },
                child: Actions(
                  actions: <Type, Action<Intent>>{ScrollIntent: ScrollAction()},
                  child: TwoDimensionalScrollable(
                    horizontalDetails: ScrollableDetails.horizontal(
                      controller: horizontal,
                    ),
                    verticalDetails: ScrollableDetails.vertical(
                      controller: vertical,
                    ),
                    incrementCalculator: increment == null
                        ? null
                        : (details) {
                            calls.add((
                              details.type,
                              details.metrics.axisDirection,
                              details.metrics.pixels,
                              details.metrics.viewportDimension,
                            ));
                            return increment;
                          },
                    viewportBuilder:
                        (context, verticalOffset, horizontalOffset) {
                          return LayoutBuilder(
                            builder: (context, constraints) {
                              horizontalOffset.applyViewportDimension(
                                constraints.maxWidth,
                              );
                              verticalOffset.applyViewportDimension(
                                constraints.maxHeight,
                              );
                              horizontalOffset.applyContentDimensions(0, 400);
                              verticalOffset.applyContentDimensions(0, 600);
                              return Focus(
                                focusNode: cell,
                                child: const SizedBox.expand(),
                              );
                            },
                          );
                        },
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.pump();
      }

      await build(37.5);
      cell.requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(horizontal.offset, 37.5);
      expect(calls, [
        (ScrollIncrementType.line, AxisDirection.right, 0.0, 800.0),
      ]);
      await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
      await tester.pumpAndSettle();
      expect(calls, hasLength(1));
      expect(vertical.offset, 0);

      await build(0);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(horizontal.offset, 37.5);
      expect(calls.last, (
        ScrollIncrementType.line,
        AxisDirection.right,
        37.5,
        800.0,
      ));

      await build(null);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(horizontal.offset, 87.5);
      expect(calls, hasLength(2));
      expect(cell.hasPrimaryFocus, isTrue);
    },
  );
}
