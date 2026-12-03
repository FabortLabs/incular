import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _LiveAlphaFlow extends FlowDelegate {
  _LiveAlphaFlow(this.alpha) : super(repaint: alpha);
  final ValueNotifier<double> alpha;

  @override
  void paintChildren(FlowPaintingContext context) {
    final value = alpha.value;
    if (value >= 0) context.paintChild(0, opacity: value);
  }

  @override
  bool shouldRepaint(_LiveAlphaFlow oldDelegate) => alpha != oldDelegate.alpha;
}

void main() {
  testWidgets(
    'Flow reveals a live child in the same repaint after zero opacity',
    (tester) async {
      final alpha = ValueNotifier<double>(-1);
      addTearDown(alpha.dispose);
      final key = GlobalKey();
      var taps = 0;
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Stack(
              fit: StackFit.expand,
              children: [
                const ColoredBox(color: ui.Color(0xffff0000)),
                Center(
                  child: SizedBox.square(
                    dimension: 20,
                    child: Flow(
                      delegate: _LiveAlphaFlow(alpha),
                      children: [
                        GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: () => taps++,
                          child: const ColoredBox(color: ui.Color(0xff00ff00)),
                        ),
                      ],
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      );
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      for (final (value, expectedTaps) in [
        (-1.0, 0),
        (0.0, 1),
        (1.0, 2),
        (0.0, 3),
        (1.0, 4),
      ]) {
        alpha.value = value;
        await tester.pump();
        final image = (await tester.runAsync(() => boundary.toImage()))!;
        expect((image.width, image.height), (800, 600));
        final rgba = (await tester.runAsync(
          () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
        ))!;
        image.dispose();
        for (var y = 0; y < 600; y++) {
          for (var x = 0; x < 800; x++) {
            final inside =
                value == 1 && x >= 390 && x < 410 && y >= 290 && y < 310;
            final actual = rgba.getUint32((y * 800 + x) * 4);
            if (actual != (inside ? 0x00ff00ff : 0xff0000ff)) {
              fail('alpha=$value unexpected pixel at ($x, $y): $actual');
            }
          }
        }
        await tester.tapAt(const ui.Offset(400, 300));
        expect(taps, expectedTaps, reason: 'alpha=$value');
      }
    },
  );
}
