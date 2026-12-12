import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('inner horizontal dimension wins a single diagonal pointer signal',
      (WidgetTester tester) async {
    final ScrollController horizontal = ScrollController();
    final ScrollController vertical = ScrollController();
    addTearDown(horizontal.dispose);
    addTearDown(vertical.dispose);

    await tester.pumpWidget(
      MediaQuery(
        data: const MediaQueryData(size: Size(800, 600)),
        child: Directionality(
          textDirection: TextDirection.ltr,
          child: TwoDimensionalScrollable(
            horizontalDetails: ScrollableDetails.horizontal(controller: horizontal),
            verticalDetails: ScrollableDetails.vertical(controller: vertical),
            viewportBuilder: (BuildContext context, verticalOffset, horizontalOffset) {
              return LayoutBuilder(
                builder: (BuildContext context, BoxConstraints constraints) {
                  horizontalOffset.applyViewportDimension(constraints.maxWidth);
                  verticalOffset.applyViewportDimension(constraints.maxHeight);
                  horizontalOffset.applyContentDimensions(0, 400);
                  verticalOffset.applyContentDimensions(0, 600);
                  return const SizedBox.expand();
                },
              );
            },
          ),
        ),
      ),
    );

    Future<void> send(Offset delta) async {
      await tester.sendEventToBinding(
        PointerScrollEvent(
          position: const Offset(100, 100),
          kind: PointerDeviceKind.mouse,
          scrollDelta: delta,
        ),
      );
      await tester.pump();
    }

    await send(const Offset(60, 35));
    expect(horizontal.offset, 60);
    expect(vertical.offset, 0);
    await send(const Offset(0, 35));
    expect(horizontal.offset, 60);
    expect(vertical.offset, 35);

    horizontal.jumpTo(horizontal.position.maxScrollExtent);
    await tester.pump();
    await send(const Offset(60, 35));
    expect(horizontal.offset, 400);
    expect(vertical.offset, 70);
  });
}
