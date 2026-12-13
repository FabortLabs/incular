import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final position = FixedScrollMetrics(
    minScrollExtent: 0,
    maxScrollExtent: 400,
    pixels: 35,
    viewportDimension: 100,
    axisDirection: AxisDirection.down,
    devicePixelRatio: 1,
  );

  test('inherited user rejection is not inherited implicit rejection', () {
    const never = NeverScrollableScrollPhysics();
    final clamping = const ClampingScrollPhysics().applyTo(never);
    final bouncing = const BouncingScrollPhysics().applyTo(clamping);
    for (final outer in [clamping, bouncing]) {
      expect(outer.shouldAcceptUserOffset(position), isFalse);
      expect(outer.allowUserScrolling, isTrue);
      expect(outer.allowImplicitScrolling, isTrue);
      expect(outer.allowSelectionEdgeScrolling, isTrue);
    }
    final innerClamping = never.applyTo(const ClampingScrollPhysics());
    expect(innerClamping.shouldAcceptUserOffset(position), isFalse);
    expect(innerClamping.allowUserScrolling, isFalse);
    expect(innerClamping.allowImplicitScrolling, isFalse);

    final always = const AlwaysScrollableScrollPhysics().applyTo(clamping);
    expect(always.shouldAcceptUserOffset(position), isTrue);
    expect(always.allowImplicitScrolling, isTrue);
    final page = const PageScrollPhysics().applyTo(never);
    expect(page.shouldAcceptUserOffset(position), isFalse);
    expect(page.allowImplicitScrolling, isFalse);
    expect(page.allowSelectionEdgeScrolling, isFalse);
  });

  testWidgets('partly clipped rows reveal through a clamping wrapper', (
    WidgetTester tester,
  ) async {
    final controller = ScrollController(initialScrollOffset: 35);
    const first = ValueKey<String>('first');
    const never = NeverScrollableScrollPhysics();
    for (final physics in <ScrollPhysics>[
      const ClampingScrollPhysics().applyTo(never),
      never.applyTo(const ClampingScrollPhysics()),
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: ListView(
            controller: controller,
            physics: physics,
            children: <Widget>[
              const SizedBox(key: first, height: 140),
              for (int index = 1; index < 10; index++)
                const SizedBox(height: 140),
            ],
          ),
        ),
      );
      controller.jumpTo(35);
      await tester.pump();
      final target = tester.renderObject(find.byKey(first));
      target.showOnScreen();
      await tester.pump();
      expect(controller.offset, physics is ClampingScrollPhysics ? 0 : 35);
    }
    await tester.pumpWidget(const SizedBox());
    controller.dispose();
  });
}
