import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _CorrectingSliver extends LeafRenderObjectWidget {
  const _CorrectingSliver(this.onCorrection);

  final VoidCallback onCorrection;

  @override
  _RenderCorrectingSliver createRenderObject(BuildContext context) =>
      _RenderCorrectingSliver(onCorrection);
}

class _RenderCorrectingSliver extends RenderSliver {
  _RenderCorrectingSliver(this.onCorrection);

  final VoidCallback onCorrection;
  int remaining = 5;

  @override
  void performLayout() {
    if (remaining > 0) {
      remaining--;
      onCorrection();
      geometry = const SliverGeometry(scrollOffsetCorrection: 1);
    } else {
      geometry = const SliverGeometry(scrollExtent: 5);
    }
  }
}

void main() {
  testWidgets('cold short viewport resolves finite layout corrections', (tester) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    var corrections = 0;
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          controller: controller,
          slivers: List<Widget>.generate(
            30,
            (_) => _CorrectingSliver(() => corrections++),
          ),
        ),
      ),
    );
    expect(corrections, 150);
    expect(controller.position.minScrollExtent, 0);
    expect(controller.position.maxScrollExtent, 0);
    final pixelsAtLayout = controller.offset;
    await tester.pumpAndSettle();
    expect(corrections, 150);
    expect([pixelsAtLayout, controller.offset], [150, 0]);
  });
}
