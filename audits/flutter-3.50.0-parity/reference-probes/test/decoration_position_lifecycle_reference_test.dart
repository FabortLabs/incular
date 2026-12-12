import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Counter extends StatefulWidget {
  const _Counter();

  @override
  State<_Counter> createState() => _CounterState();
}

class _CounterState extends State<_Counter> {
  int taps = 0;

  @override
  Widget build(BuildContext context) => GestureDetector(
    onTap: () => setState(() => taps++),
    child: const ColoredBox(
      color: Color(0xFF0000FF),
      child: SizedBox(width: 80, height: 60),
    ),
  );
}

void main() {
  for (final (label, shapes) in [
    ('rectangle', List<BoxShape>.filled(3, BoxShape.rectangle)),
    ('circle', List<BoxShape>.filled(3, BoxShape.circle)),
    (
      'circle/rectangle/circle',
      [BoxShape.circle, BoxShape.rectangle, BoxShape.circle],
    ),
  ]) {
    testWidgets(
      'switching $label decoration position repaints without replacing child state',
      (tester) async {
        final capture = GlobalKey();
        _CounterState? initial;

        for (final (index, position) in [
          (0, DecorationPosition.background),
          (1, DecorationPosition.foreground),
          (2, DecorationPosition.background),
        ]) {
          await tester.pumpWidget(
            Center(
              child: RepaintBoundary(
                key: capture,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: const Color(0x80FF0000),
                    shape: shapes[index],
                  ),
                  position: position,
                  child: const _Counter(),
                ),
              ),
            ),
          );
          final state = tester.state<_CounterState>(find.byType(_Counter));
          initial ??= state;
          expect(state, same(initial));
          expect(state.taps, index);

          final boundary = tester.renderObject<RenderRepaintBoundary>(
            find.byKey(capture),
          );
          final pixel = await tester.runAsync(() async {
            final image = await boundary.toImage();
            try {
              final bytes = (await image.toByteData(
                format: ui.ImageByteFormat.rawRgba,
              ))!;
              final at = (20 * image.width + 20) * 4;
              return List<int>.generate(
                4,
                (index) => bytes.getUint8(at + index),
              );
            } finally {
              image.dispose();
            }
          });
          expect(pixel, isNotNull);
          if (position == DecorationPosition.background) {
            expect(pixel, [0, 0, 255, 255]);
          } else {
            expect(pixel![0], closeTo(128, 1));
            expect(pixel[1], 0);
            expect(pixel[2], closeTo(127, 1));
            expect(pixel[3], 255);
          }
          await tester.tap(find.byType(_Counter));
          await tester.pump();
          expect(state.taps, index + 1);
        }
      },
    );
  }
}
