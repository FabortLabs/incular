import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Future<List<double>> run(
  WidgetTester tester, {
  required bool swap,
  double? reboundEdge,
}) async {
  final rebound = reboundEdge != null;
  final trailing = reboundEdge == 3400;
  final first = ScrollController(initialScrollOffset: reboundEdge ?? 200);
  final next = ScrollController(initialScrollOffset: 900);
  addTearDown(first.dispose);
  addTearDown(next.dispose);
  final trace = <String>[];
  const content = ValueKey('content');
  Matcher progressingFrom(double pixels) =>
      trailing ? lessThan(pixels) : greaterThan(pixels);
  Matcher outside(double edge) => trailing ? greaterThan(edge) : lessThan(edge);

  Widget scene(ScrollController controller) => Directionality(
    textDirection: TextDirection.ltr,
    child: NotificationListener<ScrollNotification>(
      onNotification: (event) {
        if (event is ScrollStartNotification) trace.add('start');
        if (event is ScrollEndNotification) trace.add('end');
        return false;
      },
      child: SingleChildScrollView(
        controller: controller,
        physics: rebound
            ? const BouncingScrollPhysics(
                parent: AlwaysScrollableScrollPhysics(),
              )
            : const ClampingScrollPhysics(),
        dragStartBehavior: DragStartBehavior.down,
        child: const SizedBox(key: content, width: 800, height: 4000),
      ),
    ),
  );
  await tester.pumpWidget(scene(first));
  final position = first.position;
  final drag = await tester.createGesture();
  await drag.down(const Offset(400, 400));
  for (var tick = 1; tick <= 6; tick++) {
    await drag.moveBy(
      Offset(0, rebound && !trailing ? 16 : -16),
      timeStamp: Duration(milliseconds: 16 * tick),
    );
    await tester.pump(const Duration(milliseconds: 16));
  }
  if (reboundEdge != null) {
    expect(first.offset, outside(reboundEdge));
    await tester.pump(const Duration(milliseconds: 100));
  }
  await drag.up(timeStamp: Duration(milliseconds: rebound ? 200 : 100));
  final release = first.offset;
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 80));
  final atSwap = first.offset;
  expect(atSwap, progressingFrom(release));
  if (reboundEdge != null) expect(atSwap, outside(reboundEdge));
  expect(first.position.isScrollingNotifier.value, isTrue);
  expect(trace, ['start']);
  final current = swap ? next : first;
  await tester.pumpWidget(scene(current));
  expect(current.position, same(position));
  expect(current.offset, atSwap);
  expect(current.position.isScrollingNotifier.value, isTrue);
  if (swap) expect(first.hasClients, isFalse);

  final samples = [atSwap];
  for (final frame in [40, 70]) {
    await tester.pump(Duration(milliseconds: frame));
    expect(current.offset, progressingFrom(samples.last));
    expect(tester.getTopLeft(find.byKey(content)).dy, -current.offset);
    samples.add(current.offset);
  }
  await tester.pumpAndSettle();
  expect(current.position.isScrollingNotifier.value, isFalse);
  expect(trace, ['start', 'end']);
  samples.add(current.offset);
  await tester.pumpWidget(const SizedBox());
  return samples;
}

void main() {
  testWidgets('swapping controllers does not interrupt a released fling', (
    tester,
  ) async {
    final control = await run(tester, swap: false);
    expect(await run(tester, swap: true), control);
  });

  testWidgets('swapping controllers does not interrupt a released rebound', (
    tester,
  ) async {
    for (final edge in [0.0, 3400.0]) {
      final control = await run(tester, swap: false, reboundEdge: edge);
      expect(control.last, edge);
      expect(await run(tester, swap: true, reboundEdge: edge), control);
    }
  });
}
