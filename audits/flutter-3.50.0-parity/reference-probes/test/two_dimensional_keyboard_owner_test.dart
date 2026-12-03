import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'keyboard scroll finds the inner horizontal dimension before an outer list',
    (WidgetTester tester) async {
      final outer = ScrollController();
      final horizontal = ScrollController();
      final vertical = ScrollController();
      final cell = FocusNode();
      final outside = FocusNode();
      addTearDown(outer.dispose);
      addTearDown(horizontal.dispose);
      addTearDown(vertical.dispose);
      addTearDown(cell.dispose);
      addTearDown(outside.dispose);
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
                child: SingleChildScrollView(
                  controller: outer,
                  child: Column(
                    children: [
                      SizedBox(
                        height: 200,
                        child: TwoDimensionalScrollable(
                          horizontalDetails: ScrollableDetails.horizontal(
                            controller: horizontal,
                          ),
                          verticalDetails: ScrollableDetails.vertical(
                            controller: vertical,
                          ),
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
                                    horizontalOffset.applyContentDimensions(
                                      0,
                                      400,
                                    );
                                    verticalOffset.applyContentDimensions(
                                      0,
                                      600,
                                    );
                                    return Focus(
                                      focusNode: cell,
                                      child: const SizedBox.expand(),
                                    );
                                  },
                                );
                              },
                        ),
                      ),
                      Focus(
                        focusNode: outside,
                        child: const SizedBox(height: 100),
                      ),
                      const SizedBox(height: 1000),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      cell.requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(horizontal.offset, 50);
      expect(vertical.offset, 0);
      expect(outer.offset, 0);
      await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
      await tester.pumpAndSettle();
      expect(horizontal.offset, 50);
      expect(vertical.offset, 0);
      expect(outer.offset, 0);
      expect(cell.hasPrimaryFocus, isTrue);

      outside.requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
      await tester.pumpAndSettle();
      expect(outer.offset, 480);
      expect(horizontal.offset, 50);
    },
  );
}
