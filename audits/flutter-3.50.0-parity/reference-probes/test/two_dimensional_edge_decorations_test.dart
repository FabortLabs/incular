import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class RecordingBehavior extends ScrollBehavior {
  RecordingBehavior(this.calls);

  final Map<AxisDirection, Clip?> calls;

  @override
  Widget buildOverscrollIndicator(
    BuildContext context,
    Widget child,
    ScrollableDetails details,
  ) {
    calls[details.direction] = details.decorationClipBehavior;
    return super.buildOverscrollIndicator(context, child, details);
  }
}

void main() {
  testWidgets('the neutral grid decorates both Android scroll edges', (
    WidgetTester tester,
  ) async {
    final horizontal = ScrollController();
    final vertical = ScrollController();
    addTearDown(horizontal.dispose);
    addTearDown(vertical.dispose);
    final clips = <AxisDirection, Clip?>{};
    final accepted = <Axis>[];
    var confirmations = 0;

    await tester.pumpWidget(
      MediaQuery(
        data: const MediaQueryData(size: Size(800, 600)),
        child: Directionality(
          textDirection: TextDirection.ltr,
          child: ScrollConfiguration(
            behavior: RecordingBehavior(clips),
            child: NotificationListener<OverscrollIndicatorNotification>(
              onNotification: (notification) {
                expect(notification.leading, isTrue);
                confirmations++;
                return false;
              },
              child: NotificationListener<OverscrollNotification>(
                onNotification: (notification) {
                  if (notification.dragDetails != null) {
                    accepted.add(notification.metrics.axis);
                  }
                  return false;
                },
                child: Center(
                  child: SizedBox(
                    width: 320,
                    height: 260,
                    child: TwoDimensionalScrollable(
                      horizontalDetails: ScrollableDetails.horizontal(
                        controller: horizontal,
                        decorationClipBehavior: Clip.antiAlias,
                      ),
                      verticalDetails: ScrollableDetails.vertical(
                        controller: vertical,
                        decorationClipBehavior: Clip.antiAliasWithSaveLayer,
                      ),
                      viewportBuilder: (_, verticalOffset, horizontalOffset) =>
                          LayoutBuilder(
                            builder: (_, constraints) {
                              horizontalOffset.applyViewportDimension(
                                constraints.maxWidth,
                              );
                              verticalOffset.applyViewportDimension(
                                constraints.maxHeight,
                              );
                              horizontalOffset.applyContentDimensions(0, 500);
                              verticalOffset.applyContentDimensions(0, 500);
                              return const SizedBox.expand();
                            },
                          ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final indicators = find.byType(GlowingOverscrollIndicator);
    expect(indicators, findsNWidgets(2));
    expect(
      tester
          .widgetList<GlowingOverscrollIndicator>(indicators)
          .map((indicator) => indicator.axisDirection),
      [AxisDirection.down, AxisDirection.right],
    );
    expect(clips, {
      AxisDirection.right: Clip.antiAlias,
      AxisDirection.down: Clip.antiAliasWithSaveLayer,
    });

    for (final (axis, delta) in [
      (Axis.horizontal, const Offset(80, 0)),
      (Axis.vertical, const Offset(0, 80)),
    ]) {
      accepted.clear();
      confirmations = 0;
      final touch = await tester.startGesture(const Offset(400, 300));
      await touch.moveBy(delta / 2);
      await tester.pump(const Duration(milliseconds: 20));
      await touch.moveBy(delta / 2);
      await tester.pump(const Duration(milliseconds: 20));
      await touch.up();
      await tester.pumpAndSettle();
      expect(confirmations, 1);
      expect(accepted, isNotEmpty);
      expect(accepted.every((value) => value == axis), isTrue);
      expect((horizontal.offset, vertical.offset), (0.0, 0.0));
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));
}
