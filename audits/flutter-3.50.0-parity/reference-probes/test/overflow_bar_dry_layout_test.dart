import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'dry OverflowBar switches at the exact fitting width without moving children',
    (tester) async {
      const exact = BoxConstraints(maxWidth: 164, maxHeight: 400);
      const narrow = BoxConstraints(maxWidth: 163.75, maxHeight: 400);
      const barKey = ValueKey('bar');
      const keys = [ValueKey(0), ValueKey(1), ValueKey(2)];

      for (final aligned in [false, true]) {
        Widget frame(BoxConstraints bounds) => Center(
          child: ConstrainedBox(
            constraints: bounds,
            child: OverflowBar(
              key: barKey,
              textDirection: TextDirection.ltr,
              spacing: 10,
              overflowSpacing: 3,
              alignment: aligned ? MainAxisAlignment.center : null,
              children: [
                SizedBox.square(key: keys[0], dimension: 48),
                SizedBox.square(key: keys[1], dimension: 64),
                SizedBox.square(key: keys[2], dimension: 32),
              ],
            ),
          ),
        );
        await tester.pumpWidget(
          frame(const BoxConstraints(maxWidth: 200, maxHeight: 400)),
        );
        final bar = tester.renderObject<RenderBox>(find.byKey(barKey));
        final positions = keys
            .map((key) => tester.getTopLeft(find.byKey(key)))
            .toList();
        final initial = Size(aligned ? 200 : 164, 64);
        expect(bar.size, initial);
        expect(bar.getDryLayout(exact), const Size(164, 64));
        expect(bar.getDryLayout(narrow), const Size(163.75, 150));
        expect(bar.size, initial);
        expect(
          keys.map((key) => tester.getTopLeft(find.byKey(key))),
          positions,
        );
        await tester.pumpWidget(frame(narrow));
        expect(bar.size, const Size(163.75, 150));
      }

      await tester.pumpWidget(
        const Center(child: OverflowBar(textDirection: TextDirection.ltr)),
      );
      final empty = tester.renderObject<RenderBox>(find.byType(OverflowBar));
      expect(
        empty.getDryLayout(
          const BoxConstraints(
            minWidth: 5,
            maxWidth: 200,
            minHeight: 8,
            maxHeight: 120,
          ),
        ),
        const Size(5, 8),
      );
    },
  );
  testWidgets('dry OverflowBar baseline follows Flutter measurement order', (
    tester,
  ) async {
    const wide = BoxConstraints(maxWidth: 100, maxHeight: 100);
    const narrow = BoxConstraints(maxWidth: 50, maxHeight: 100);
    const shortKey = ValueKey('short glyph');
    for (final (direction, wideBaseline, narrowBaseline) in [
      (VerticalDirection.down, 24.0, 24.0),
      (VerticalDirection.up, 20.0, 12.0),
    ]) {
      await tester.pumpWidget(
        Center(
          child: ConstrainedBox(
            constraints: wide,
            child: OverflowBar(
              spacing: 8,
              overflowSpacing: 3,
              overflowDirection: direction,
              textDirection: TextDirection.ltr,
              children: const [
                Text(
                  'a',
                  textDirection: TextDirection.ltr,
                  style: TextStyle(fontFamily: 'FlutterTest', fontSize: 32),
                ),
                Text(
                  'a',
                  key: shortKey,
                  textDirection: TextDirection.ltr,
                  style: TextStyle(fontFamily: 'FlutterTest', fontSize: 16),
                ),
              ],
            ),
          ),
        ),
      );
      final finder = find.byType(OverflowBar);
      final bar = tester.renderObject<RenderBox>(finder);
      final before = tester.getTopLeft(find.byKey(shortKey));
      expect(before.dy - tester.getTopLeft(finder).dy, 8);
      expect(bar.getDryBaseline(wide, TextBaseline.alphabetic), wideBaseline);
      expect(
        bar.getDryBaseline(narrow, TextBaseline.alphabetic),
        narrowBaseline,
      );
      expect(bar.size, const Size(56, 32));
      expect(tester.getTopLeft(find.byKey(shortKey)), before);
    }
  });
  testWidgets('OverflowBar intrinsic height uses minimum child widths', (
    tester,
  ) async {
    const text = Text(
      'aa aa',
      textDirection: TextDirection.ltr,
      style: TextStyle(fontFamily: 'FlutterTest', fontSize: 10),
    );
    const bar = OverflowBar(
      spacing: 8,
      overflowSpacing: 3,
      textDirection: TextDirection.ltr,
      children: [text, text],
    );
    const bounds = BoxConstraints(maxWidth: 55, maxHeight: 100);
    Widget frame(Widget child) => Center(
      child: ConstrainedBox(constraints: bounds, child: child),
    );

    await tester.pumpWidget(frame(bar));
    final render = tester.renderObject<RenderBox>(find.byType(OverflowBar));
    expect(render.getMinIntrinsicWidth(10), 48);
    expect(render.getMaxIntrinsicWidth(10), 108);
    expect(render.getMinIntrinsicHeight(55), 10);
    expect(render.getMaxIntrinsicHeight(55), 10);
    expect(render.getMaxIntrinsicHeight(47), 43);
    expect(render.getDryLayout(bounds), const Size(55, 23));
    await tester.pumpWidget(frame(const IntrinsicHeight(child: bar)));
    expect(tester.getSize(find.byType(IntrinsicHeight)), const Size(55, 10));
  });

  testWidgets('intrinsic OverflowBar height does not execute a LayoutBuilder', (
    tester,
  ) async {
    var calls = 0;
    final errors = <String>[];
    final previous = FlutterError.onError;
    FlutterError.onError = (details) => errors.add(details.exceptionAsString());
    try {
      await tester.pumpWidget(
        Center(
          child: IntrinsicHeight(
            child: OverflowBar(
              textDirection: TextDirection.ltr,
              children: [
                LayoutBuilder(
                  builder: (_, _) {
                    calls++;
                    return const SizedBox.shrink();
                  },
                ),
              ],
            ),
          ),
        ),
      );
      await tester.pumpWidget(const SizedBox.shrink());
    } finally {
      FlutterError.onError = previous;
    }
    expect(
      errors.any(
        (error) => error.startsWith(
          'LayoutBuilder does not support returning intrinsic dimensions.',
        ),
      ),
      true,
    );
    expect(calls, 0);
  });
}
