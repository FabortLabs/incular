import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Target extends LeafRenderObjectWidget {
  const _Target(this.id, {required super.key});
  final int id;

  @override
  RenderObject createRenderObject(BuildContext context) => _HitSliver(id);
}

// No box child: the retained sliver itself reports a translucent hit in
// its logical main-axis coordinate system.
class _HitSliver extends RenderSliver {
  _HitSliver(this.id);
  final int id;

  @override
  void performLayout() {
    geometry = SliverGeometry(
      paintExtent: constraints.remainingPaintExtent,
      maxPaintExtent: constraints.remainingPaintExtent,
      layoutExtent: 0,
    );
  }

  @override
  bool hitTest(
    SliverHitTestResult result, {
    required double mainAxisPosition,
    required double crossAxisPosition,
  }) {
    if (mainAxisPosition >= 0 &&
        mainAxisPosition < geometry!.hitTestExtent &&
        crossAxisPosition >= 0 &&
        crossAxisPosition < constraints.crossAxisExtent) {
      result.add(SliverHitTestEntry(
        this,
        mainAxisPosition: mainAxisPosition,
        crossAxisPosition: crossAxisPosition,
      ));
    }
    return false;
  }
}

void main() {
  testWidgets('Both growth directions include their shared center edge', (
    WidgetTester tester,
  ) async {
    for (final SliverPaintOrder order in SliverPaintOrder.values) {
      await tester.pumpWidget(Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          paintOrder: order,
          center: const ValueKey<int>(2),
          anchor: 0.5,
          slivers: List<Widget>.generate(5, (int i) => _Target(i, key: ValueKey<int>(i))),
        ),
      ));
      for (final double y in <double>[299, 300, 301]) {
        final HitTestResult hit = tester.hitTestOnBinding(Offset(400, y));
        final Iterable<int> expected = y < 300
            ? <int>[0, 1]
            : y > 300
                ? <int>[2, 3, 4]
                : <int>[0, 1, 2, 3, 4];
        expect(
          hit.path.map((entry) => entry.target).whereType<_HitSliver>().map((sliver) => sliver.id),
          order == SliverPaintOrder.firstIsTop ? expected : expected.toList().reversed,
          reason: '$order at $y',
        );
      }
    }
  });
}
