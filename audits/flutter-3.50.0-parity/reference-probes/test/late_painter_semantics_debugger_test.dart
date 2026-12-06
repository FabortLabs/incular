import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _RegionPainter extends CustomPainter {
  _RegionPainter(this.onRegion);

  final VoidCallback onRegion;

  @override
  void paint(Canvas canvas, Size size) {}

  @override
  bool shouldRepaint(_RegionPainter oldDelegate) => false;

  @override
  SemanticsBuilderCallback get semanticsBuilder => (size) {
    onRegion();
    return [
      CustomPainterSemantics(
        rect: Offset.zero & size,
        properties: const SemanticsProperties(
          label: 'painted region',
          textDirection: TextDirection.ltr,
        ),
      ),
    ];
  };
}

void main() {
  testWidgets(
    'A debugger mounted during layout activates sibling painter semantics in that frame',
    (tester) async {
      final show = ValueNotifier(false);
      addTearDown(show.dispose);
      var builds = 0;
      final painter = _RegionPainter(() => builds++);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Column(
            children: [
              SizedBox(
                width: 42,
                height: 26,
                child: CustomPaint(painter: painter),
              ),
              ValueListenableBuilder<bool>(
                valueListenable: show,
                builder: (_, visible, _) => LayoutBuilder(
                  builder: (_, _) => visible
                      ? const SemanticsDebugger(
                          child: SizedBox(width: 42, height: 26),
                        )
                      : const SizedBox(width: 42, height: 26),
                ),
              ),
            ],
          ),
        ),
      );
      expect(builds, 0);
      show.value = true;
      await tester.pump();
      expect(builds, 1);
      expect(tester.binding.pipelineOwner.semanticsOwner, isNotNull);
    },
    semanticsEnabled: false,
  );
}
