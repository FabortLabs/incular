import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('trace range-maintaining rebound with the real test-view DPR', (
    tester,
  ) async {
    final ScrollController controller = ScrollController();
    addTearDown(controller.dispose);
    final item = GlobalKey();
    Widget build(bool two) => Directionality(
      textDirection: TextDirection.rtl,
      child: ScrollConfiguration(
        behavior: const ScrollBehavior().copyWith(
          overscroll: false,
          scrollbars: false,
        ),
        child: Center(
          child: SizedBox.square(
            dimension: 100,
            child: ListView(
              controller: controller,
              physics: const BouncingScrollPhysics(
                parent: AlwaysScrollableScrollPhysics(
                  parent: RangeMaintainingScrollPhysics(),
                ),
              ),
              children: <Widget>[
                SizedBox(height: 100, child: Placeholder(key: item)),
                if (two) const SizedBox(height: 100, child: Placeholder()),
              ],
            ),
          ),
        ),
      ),
    );

    await tester.pumpWidget(build(false));
    final Finder row = find.byKey(item);
    final first = await tester.startGesture(tester.getCenter(row));
    await tester.pump();
    await first.moveBy(const Offset(0, -50));
    await tester.pump();
    final double hold = controller.offset;
    await tester.pumpWidget(build(true));
    expect(controller.offset, hold);
    await first.up();
    expect(await tester.pumpAndSettle(), 1);

    final second = await tester.startGesture(tester.getCenter(row));
    await tester.pump();
    await second.moveBy(const Offset(0, -100));
    await tester.pump();
    final double before =
        controller.offset - controller.position.maxScrollExtent;
    await tester.pumpWidget(build(false));
    expect(controller.offset - controller.position.maxScrollExtent, before);
    await second.up();

    final List<double> offsets = [];
    final List<bool> scheduled = [];
    final List<bool> scrolling = [];
    for (int i = 0; i < 20; ++i) {
      await tester.pump(const Duration(milliseconds: 100));
      offsets.add(controller.offset);
      scheduled.add(tester.binding.hasScheduledFrame);
      scrolling.add(controller.position.isScrollingNotifier.value);
      if (!tester.binding.hasScheduledFrame) {
        break;
      }
    }
    // Keep physical samples visible in the reference run's machine report.
    debugPrint(
      'INCULAR_RANGE dpr=${controller.position.devicePixelRatio}; before=$before; '
      'offsets=$offsets; scheduled=$scheduled',
    );
    expect(controller.position.devicePixelRatio, 3.0);
    expect(before, 50.0);
    const List<double> expected = <double>[
      50.0,
      18.57511436536831,
      6.900628466755507,
      2.5635736232654027,
      0.9523639409892819,
      0.35380184437275153,
      0.0,
      0.0,
    ];
    expect(offsets, hasLength(expected.length));
    for (int i = 0; i < expected.length; ++i) {
      expect(offsets[i], closeTo(expected[i], 1e-8));
    }
    expect(scrolling, <bool>[true, true, true, true, true, true, false, false]);
    expect(scheduled, <bool>[true, true, true, true, true, true, true, false]);
  });
}
