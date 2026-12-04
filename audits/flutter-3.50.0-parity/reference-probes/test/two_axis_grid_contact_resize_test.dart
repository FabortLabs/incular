import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const modes = [DiagonalDragBehavior.none, DiagonalDragBehavior.free];
  for (final (mode, tappable, fromDown) in [
    for (final mode in modes) ...[
      (mode, false, true),
      (mode, true, true),
      (mode, true, false),
    ],
  ]) {
    testWidgets(
      'A held ${mode.name} grid contact after shrinking and regrowing one axis'
      '${tappable ? ' over a tappable cell' : ''}'
      '${fromDown ? '' : ' starting at drag acceptance'}',
      (tester) async {
        var taps = 0;
        final horizontal = ScrollController();
        final vertical = ScrollController();
        addTearDown(horizontal.dispose);
        addTearDown(vertical.dispose);
        Future<void> build(int columns) => tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: TwoDimensionalScrollable(
              diagonalDragBehavior: mode,
              dragStartBehavior: fromDown
                  ? DragStartBehavior.down
                  : DragStartBehavior.start,
              horizontalDetails: ScrollableDetails.horizontal(
                controller: horizontal,
                physics: const ClampingScrollPhysics(),
              ),
              verticalDetails: ScrollableDetails.vertical(
                controller: vertical,
                physics: const ClampingScrollPhysics(),
              ),
              viewportBuilder: (_, v, h) => _Viewport(
                verticalOffset: v,
                horizontalOffset: h,
                delegate: TwoDimensionalChildBuilderDelegate(
                  maxXIndex: columns - 1,
                  maxYIndex: 5,
                  builder: (_, cell) {
                    const body = ColoredBox(color: Color(0xff91bfff));
                    return tappable
                        ? GestureDetector(
                            key: ValueKey(cell),
                            behavior: HitTestBehavior.opaque,
                            onTap: () => taps++,
                            child: body,
                          )
                        : ColoredBox(key: ValueKey(cell), color: body.color);
                  },
                ),
              ),
            ),
          ),
        );
        (double, double) offsets() => (horizontal.offset, vertical.offset);
        await build(7);
        horizontal.jumpTo(140);
        vertical.jumpTo(100);
        await tester.pump();
        final cell = find.byKey(
          const ValueKey(ChildVicinity(xIndex: 1, yIndex: 1)),
        );
        final element = tester.element(cell);
        final horizontalPosition = horizontal.position;
        final verticalPosition = vertical.position;
        expect(tester.getTopLeft(cell), const Offset(60, 100));
        final hold = await tester.startGesture(const Offset(240, 200));
        expect(offsets(), (140.0, 100.0));
        for (final columns in [4, 7]) {
          await build(columns);
          expect(horizontal.position, same(horizontalPosition));
          expect(vertical.position, same(verticalPosition));
          expect(horizontal.position.maxScrollExtent, (columns - 4) * 200);
          expect(vertical.position.maxScrollExtent, 600);
          expect(offsets(), (0.0, 100.0));
          expect(tester.element(cell), same(element));
          expect(tester.getTopLeft(cell), const Offset(200, 100));
        }
        final locked = mode == DiagonalDragBehavior.none;
        await hold.moveBy(
          const Offset(-32, -8),
          timeStamp: const Duration(milliseconds: 70),
        );
        await tester.pump();
        final afterFirst = switch ((locked, tappable, fromDown)) {
          (true, _, true) => (0.0, 108.0),
          (false, true, true) => (32.0, 108.0),
          _ => (0.0, 100.0),
        };
        expect(offsets(), afterFirst);
        await hold.moveBy(
          const Offset(-32, -24),
          timeStamp: const Duration(milliseconds: 90),
        );
        await tester.pump();
        final afterSecond = switch ((locked, tappable, fromDown)) {
          (true, _, true) => (0.0, 132.0),
          (true, _, false) => (0.0, 124.0),
          (false, true, true) => (64.0, 132.0),
          (false, true, false) => (32.0, 124.0),
          _ => (0.0, 100.0),
        };
        expect(offsets(), afterSecond);
        await tester.pump(const Duration(milliseconds: 310));
        await hold.up(timeStamp: const Duration(milliseconds: 400));
        await tester.pumpAndSettle();
        expect(offsets(), afterSecond);
        expect(taps, 0);
        final fresh = await tester.startGesture(const Offset(240, 200));
        await fresh.moveBy(
          const Offset(-32, -8),
          timeStamp: const Duration(milliseconds: 20),
        );
        await tester.pump();
        expect(offsets(), (
          afterSecond.$1 + (fromDown ? 32 : 0),
          afterSecond.$2 + (!fromDown || locked ? 0 : 8),
        ));
        await fresh.up(timeStamp: const Duration(milliseconds: 400));
        await tester.pumpAndSettle();
      },
    );
  }
  for (final (mode, active, tappable, stationary, closedMove) in [
    for (final mode in modes) ...[
      (mode, false, false, false, 0.0),
      (mode, true, true, false, 0.0),
      (mode, false, true, false, 0.0),
      (mode, false, true, true, 0.0),
      if (mode == DiagonalDragBehavior.free) ...[
        (mode, false, true, false, 4.0),
        (mode, false, true, false, 40.0),
      ],
    ],
  ]) {
    testWidgets(
      'A ${active ? 'dragging' : 'pending'} ${mode.name} grid contact loses both extents from nonzero offsets'
      '${tappable ? ' over a tappable cell' : ''}${stationary ? ' without movement' : ''}'
      '${closedMove != 0 ? ' with ${closedMove.toInt()} px movement at zero extent' : ''}',
      (tester) async {
        var taps = 0;
        final horizontal = ScrollController();
        final vertical = ScrollController();
        addTearDown(horizontal.dispose);
        addTearDown(vertical.dispose);
        Future<void> build(bool large) => tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: TwoDimensionalScrollable(
              diagonalDragBehavior: mode,
              dragStartBehavior: DragStartBehavior.down,
              horizontalDetails: ScrollableDetails.horizontal(
                controller: horizontal,
                physics: const ClampingScrollPhysics(),
              ),
              verticalDetails: ScrollableDetails.vertical(
                controller: vertical,
                physics: const ClampingScrollPhysics(),
              ),
              viewportBuilder: (_, v, h) => _Viewport(
                verticalOffset: v,
                horizontalOffset: h,
                delegate: TwoDimensionalChildBuilderDelegate(
                  maxXIndex: (large ? 7 : 4) - 1,
                  maxYIndex: (large ? 6 : 3) - 1,
                  builder: (_, cell) {
                    const body = ColoredBox(color: Color(0xff91bfff));
                    return tappable
                        ? GestureDetector(
                            key: ValueKey(cell),
                            behavior: HitTestBehavior.opaque,
                            onTap: () => taps++,
                            child: body,
                          )
                        : ColoredBox(key: ValueKey(cell), color: body.color);
                  },
                ),
              ),
            ),
          ),
        );
        (double, double) offsets() => (horizontal.offset, vertical.offset);
        await build(true);
        horizontal.jumpTo(160);
        vertical.jumpTo(120);
        await tester.pump();
        final cell = find.byKey(
          const ValueKey(ChildVicinity(xIndex: 1, yIndex: 1)),
        );
        final element = tester.element(cell);
        final horizontalPosition = horizontal.position;
        final verticalPosition = vertical.position;
        expect(tester.getTopLeft(cell), const Offset(40, 80));
        final hold = await tester.startGesture(const Offset(240, 200));
        expect(offsets(), (160.0, 120.0));
        if (active) {
          await hold.moveBy(
            const Offset(-40, -10),
            timeStamp: const Duration(milliseconds: 15),
          );
          await tester.pump();
          expect(
            offsets(),
            mode == DiagonalDragBehavior.none ? (200.0, 120.0) : (200.0, 130.0),
          );
        }
        for (final large in [false, true]) {
          await build(large);
          expect(offsets(), (0.0, 0.0));
          expect(horizontal.position, same(horizontalPosition));
          expect(vertical.position, same(verticalPosition));
          expect(horizontalPosition.maxScrollExtent, large ? 600.0 : 0.0);
          expect(verticalPosition.maxScrollExtent, large ? 600.0 : 0.0);
          expect(tester.element(cell), same(element));
          expect(tester.getTopLeft(cell), const Offset(200, 200));
          if (!large && closedMove != 0) {
            await hold.moveBy(
              Offset(-closedMove, 0),
              timeStamp: const Duration(milliseconds: 40),
            );
            await tester.pump();
            expect(offsets(), (0.0, 0.0));
            expect(taps, 0);
          }
        }
        if (stationary) {
          await hold.up(timeStamp: const Duration(milliseconds: 200));
          await tester.pumpAndSettle();
          expect(offsets(), (0.0, 0.0));
          expect(taps, 1);
          return;
        }
        final resumes =
            !active &&
            tappable &&
            closedMove < kTouchSlop &&
            mode == DiagonalDragBehavior.free;
        await hold.moveBy(
          const Offset(-32, -8),
          timeStamp: const Duration(milliseconds: 70),
        );
        await tester.pump();
        expect(offsets(), resumes ? (32.0 + closedMove, 8.0) : (0.0, 0.0));
        await hold.moveBy(
          const Offset(-38, -12),
          timeStamp: const Duration(milliseconds: 80),
        );
        await tester.pump();
        final settled = resumes ? (70.0 + closedMove, 20.0) : (0.0, 0.0);
        expect(offsets(), settled);
        if (resumes) {
          // Flutter's velocity tracker measures elapsed tester clock time,
          // not just the release event's timestamp, to detect a pause.
          await tester.pump(const Duration(milliseconds: 320));
        }
        await hold.up(timeStamp: Duration(milliseconds: resumes ? 400 : 84));
        await tester.pumpAndSettle();
        expect(offsets(), settled);
        expect(taps, 0);
        final fresh = await tester.startGesture(const Offset(240, 200));
        await fresh.moveBy(
          const Offset(-32, -8),
          timeStamp: const Duration(milliseconds: 20),
        );
        await tester.pump();
        expect(offsets(), (
          settled.$1 + 32,
          settled.$2 + (mode == DiagonalDragBehavior.none ? 0 : 8),
        ));
        await fresh.up(timeStamp: const Duration(milliseconds: 200));
        await tester.pumpAndSettle();
        expect(taps, 0);
        if (tappable) {
          await tester.tapAt(const Offset(240, 220));
          expect(taps, 1);
        }
      },
    );
  }
  testWidgets('Rearming a free pan does not cancel the pressed cell', (
    tester,
  ) async {
    final horizontal = ScrollController();
    final vertical = ScrollController();
    addTearDown(horizontal.dispose);
    addTearDown(vertical.dispose);
    var taps = 0;
    const cell = ValueKey(ChildVicinity(xIndex: 1, yIndex: 1));
    Future<void> build(int columns) => tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: TwoDimensionalScrollable(
          diagonalDragBehavior: DiagonalDragBehavior.free,
          dragStartBehavior: DragStartBehavior.down,
          horizontalDetails: ScrollableDetails.horizontal(
            controller: horizontal,
            physics: const ClampingScrollPhysics(),
          ),
          verticalDetails: ScrollableDetails.vertical(
            controller: vertical,
            physics: const ClampingScrollPhysics(),
          ),
          viewportBuilder: (_, v, h) => _Viewport(
            verticalOffset: v,
            horizontalOffset: h,
            delegate: TwoDimensionalChildBuilderDelegate(
              maxXIndex: columns - 1,
              maxYIndex: 5,
              builder: (_, vicinity) => GestureDetector(
                key: ValueKey(vicinity),
                behavior: HitTestBehavior.opaque,
                onTap: vicinity == cell.value
                    ? () {
                        taps++;
                      }
                    : null,
                child: const SizedBox.expand(),
              ),
            ),
          ),
        ),
      ),
    );
    await build(7);
    final target = find.byKey(cell);
    final original = tester.element(target);
    final tap = await tester.startGesture(tester.getCenter(target));
    await build(4);
    expect(horizontal.position.maxScrollExtent, 0);
    await build(7);
    expect(horizontal.position.maxScrollExtent, 600);
    expect(tester.element(target), same(original));
    expect(taps, 0);
    await tap.up();
    await tester.pump();
    expect(taps, 1);
    expect((horizontal.offset, vertical.offset), (0.0, 0.0));
  });
}

class _Viewport extends TwoDimensionalViewport {
  const _Viewport({
    required super.verticalOffset,
    required super.horizontalOffset,
    required super.delegate,
  }) : super(
         mainAxis: Axis.vertical,
         verticalAxisDirection: AxisDirection.down,
         horizontalAxisDirection: AxisDirection.right,
       );

  @override
  RenderTwoDimensionalViewport createRenderObject(BuildContext context) =>
      _RenderViewport(
        verticalOffset: verticalOffset,
        horizontalOffset: horizontalOffset,
        delegate: delegate,
        childManager: context as TwoDimensionalChildManager,
      );

  @override
  void updateRenderObject(
    BuildContext context,
    RenderTwoDimensionalViewport renderObject,
  ) {
    renderObject
      ..verticalOffset = verticalOffset
      ..horizontalOffset = horizontalOffset
      ..delegate = delegate;
  }
}

class _RenderViewport extends RenderTwoDimensionalViewport {
  _RenderViewport({
    required super.verticalOffset,
    required super.horizontalOffset,
    required super.delegate,
    required super.childManager,
  }) : super(
         mainAxis: Axis.vertical,
         verticalAxisDirection: AxisDirection.down,
         horizontalAxisDirection: AxisDirection.right,
       );

  @override
  void layoutChildSequence() {
    final bounds = delegate as TwoDimensionalChildBuilderDelegate;
    final columns = bounds.maxXIndex! + 1;
    final rows = bounds.maxYIndex! + 1;
    final maxX = math.max(0.0, columns * 200 - size.width);
    final maxY = math.max(0.0, rows * 200 - size.height);
    if (!horizontalOffset.applyContentDimensions(0, maxX)) {
      horizontalOffset.applyContentDimensions(0, maxX);
    }
    if (!verticalOffset.applyContentDimensions(0, maxY)) {
      verticalOffset.applyContentDimensions(0, maxY);
    }
    for (var y = 0; y < rows; y++) {
      for (var x = 0; x < columns; x++) {
        final child = buildOrObtainChildFor(
          ChildVicinity(xIndex: x, yIndex: y),
        )!;
        child.layout(const BoxConstraints.tightFor(width: 200, height: 200));
        parentDataOf(child).layoutOffset = Offset(
          200 * x - horizontalOffset.pixels,
          200 * y - verticalOffset.pixels,
        );
      }
    }
  }
}
