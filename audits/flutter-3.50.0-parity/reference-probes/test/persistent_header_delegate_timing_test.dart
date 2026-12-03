import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class RecordingHeader extends SliverPersistentHeaderDelegate {
  RecordingHeader(this.trace);

  final List<(double, bool)> trace;

  @override
  double get minExtent => 80;

  @override
  double get maxExtent => 200;

  @override
  Widget build(BuildContext context, double shrinkOffset, bool overlaps) {
    trace.add((shrinkOffset, overlaps));
    return SizedBox.expand(key: const ValueKey('header'));
  }

  @override
  bool shouldRebuild(RecordingHeader oldDelegate) => trace != oldDelegate.trace;
}

void main() {
  testWidgets(
    'Persistent header first builds at layout and updates at a changed shrink',
    (tester) async {
      final trace = <(double, bool)>[];
      final controller = ScrollController();
      addTearDown(controller.dispose);
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final header = SliverPersistentHeader(
        delegate: RecordingHeader(trace),
        pinned: true,
      );
      expect(trace, isEmpty);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox(
              width: double.infinity,
              height: 100,
              child: CustomScrollView(
                controller: controller,
                slivers: [header],
              ),
            ),
          ),
        ),
      );
      expect(trace, [(0.0, false)]);
      final finder = find.byKey(const ValueKey('header'));
      final original = tester.element(finder);
      expect(tester.getSize(finder).height, 200);
      controller.jumpTo(37);
      await tester.pump();
      expect(trace, [(0.0, false), (37.0, false)]);
      expect(tester.element(finder), same(original));
      expect(tester.getSize(finder).height, 163);
      await tester.binding.setSurfaceSize(const Size(500, 600));
      await tester.pump();
      expect(tester.getSize(finder), const Size(500, 163));
      expect(trace, [(0.0, false), (37.0, false)]);
    },
  );
}
