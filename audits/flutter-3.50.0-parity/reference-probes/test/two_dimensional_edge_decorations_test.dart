import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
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
    final boundary = GlobalKey();

    Future<ByteData> capture() async {
      return (await tester.runAsync(() async {
        final repaint =
            boundary.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final image = await repaint.toImage();
        try {
          expect((image.width, image.height), (800, 600));
          return (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
        } finally {
          image.dispose();
        }
      }))!;
    }

    await tester.pumpWidget(
      RepaintBoundary(
        key: boundary,
        child: MediaQuery(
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
                        viewportBuilder:
                            (
                              _,
                              verticalOffset,
                              horizontalOffset,
                            ) => LayoutBuilder(
                              builder: (_, constraints) {
                                horizontalOffset.applyViewportDimension(
                                  constraints.maxWidth,
                                );
                                verticalOffset.applyViewportDimension(
                                  constraints.maxHeight,
                                );
                                horizontalOffset.applyContentDimensions(0, 500);
                                verticalOffset.applyContentDimensions(0, 500);
                                return const ColoredBox(
                                  color: Color(0xff122850),
                                  child: SizedBox.expand(),
                                );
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

    final baseline = await capture();
    expect(baseline.getUint32((300 * 800 + 400) * 4), 0x122850ff);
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
      await tester.pump(const Duration(milliseconds: 50));
      final lit = await capture();
      var changed = 0;
      for (var index = 0; index < 800 * 600; index++) {
        if (baseline.getUint32(index * 4) == lit.getUint32(index * 4)) {
          continue;
        }
        final x = index % 800;
        final y = index ~/ 800;
        final expected = axis == Axis.horizontal
            ? x >= 240 && x < 310 && y >= 170 && y < 430
            : x >= 240 && x < 560 && y >= 170 && y < 240;
        if (!expected) {
          fail('Unexpected glow pixel ($x, $y) for $axis');
        }
        changed++;
      }
      expect(changed, greaterThan(50));
      await touch.up();
      await tester.pumpAndSettle();
      final settled = await capture();
      expect(settled.buffer.asUint8List(), baseline.buffer.asUint8List());
      expect(confirmations, 1);
      expect(accepted, isNotEmpty);
      expect(accepted.every((value) => value == axis), isTrue);
      expect((horizontal.offset, vertical.offset), (0.0, 0.0));
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));
}
