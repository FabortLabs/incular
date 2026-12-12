import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Widget overlayWith(OverlayEntry entry) => Directionality(
  textDirection: TextDirection.ltr,
  child: Overlay(initialEntries: [entry]),
);

void main() {
  const popup = Key('tracked popup');

  testWidgets('An open tooltip tracks keyboard view insets in the same overlay', (tester) async {
    final tooltip = GlobalKey<RawTooltipState>();
    final entry = OverlayEntry(
      builder: (context) => Stack(
        children: [
          Positioned(
            left: 400,
            top: 380,
            child: RawTooltip(
              key: tooltip,
              semanticsTooltip: null,
              tooltipBuilder: (context, animation) =>
                  const SizedBox(key: popup, width: 100, height: 40),
              child: const SizedBox.shrink(),
            ),
          ),
        ],
      ),
    );
    addTearDown(() {
      tester.view.resetViewInsets();
      entry.remove();
      entry.dispose();
    });
    await tester.pumpWidget(MediaQuery.fromView(view: tester.view, child: overlayWith(entry)));
    expect(tooltip.currentState!.ensureTooltipVisible(), isTrue);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 200));
    expect(tester.getTopLeft(find.byKey(popup)), const Offset(350, 380));

    tester.view.viewInsets = FakeViewPadding(bottom: 200 * tester.view.devicePixelRatio);
    await tester.pump();
    expect(tester.getTopLeft(find.byKey(popup)), const Offset(350, 340));

    tester.view.resetViewInsets();
    await tester.pump();
    expect(tester.getTopLeft(find.byKey(popup)), const Offset(350, 380));
  });

  testWidgets('A still-open tooltip reappears once its anchor transform is invertible', (tester) async {
    final tooltip = GlobalKey<RawTooltipState>();
    late StateSetter update;
    double scale = 0;
    final entry = OverlayEntry(
      builder: (context) => StatefulBuilder(
        builder: (context, setState) {
          update = setState;
          return Center(
            child: Transform.scale(
              scale: scale,
              child: RawTooltip(
                key: tooltip,
                semanticsTooltip: null,
                tooltipBuilder: (context, animation) =>
                    const SizedBox(key: popup, width: 100, height: 40),
                child: const SizedBox.square(dimension: 50),
              ),
            ),
          );
        },
      ),
    );
    addTearDown(() {
      entry.remove();
      entry.dispose();
    });
    await tester.pumpWidget(overlayWith(entry));
    expect(tooltip.currentState!.ensureTooltipVisible(), isTrue);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 200));
    expect(find.byKey(popup), findsNothing);

    update(() => scale = 1);
    await tester.pump();
    expect(find.byKey(popup), findsOneWidget);
  });
}
