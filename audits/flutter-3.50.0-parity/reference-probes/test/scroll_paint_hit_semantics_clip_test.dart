import 'package:flutter/painting.dart' show MatrixUtils;
import 'package:flutter/semantics.dart' show SemanticsNode;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

void main() {
  testWidgets('scroll repositions hits and clips semantics at viewport edges', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(800, 600);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final semantics = tester.ensureSemantics();
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final taps = <int>[];
    const labels = ['alpha', 'beta', 'gamma'];
    try {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 100,
              height: 100,
              child: ListView.builder(
                controller: controller,
                itemCount: labels.length,
                itemBuilder: (context, index) => SizedBox(
                  key: ValueKey(index),
                  height: 40,
                  child: Semantics(
                    container: true,
                    label: labels[index],
                    child: GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      excludeFromSemantics: true,
                      onTap: () => taps.add(index),
                      child: const ColoredBox(color: Color(0xffffffff)),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      Map<String, int> check(
        double pixels,
        List<double> tops,
        List<Rect> bounds,
      ) {
        final root =
            tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!;
        final ids = <String, int>{};
        final observed = <String, Rect>{};
        final scrollers = <SemanticsNode>[];
        void walk(SemanticsNode node, Matrix4 parent) {
          final global = parent.clone();
          final transform = node.transform;
          if (transform != null) {
            global.multiply(transform);
          }
          final data = node.getSemanticsData();
          if (data.scrollPosition != null) {
            scrollers.add(node);
          }
          if (labels.contains(data.label)) {
            ids[data.label] = node.id;
            observed[data.label] = MatrixUtils.transformRect(global, node.rect);
          }
          node.visitChildren((child) {
            walk(child, global);
            return true;
          });
        }

        walk(root, Matrix4.identity());
        final data = scrollers.single.getSemanticsData();
        expect(data.scrollPosition, pixels);
        expect(data.scrollExtentMin, 0);
        expect(data.scrollExtentMax, 20);
        for (var i = 0; i < labels.length; i++) {
          expect(tester.getTopLeft(find.byKey(ValueKey(i))).dy, tops[i]);
          expect(observed[labels[i]], bounds[i]);
        }
        return ids;
      }

      final before = check(
        0,
        [0, 40, 80],
        [
          const Rect.fromLTWH(0, 0, 100, 40),
          const Rect.fromLTWH(0, 40, 100, 40),
          const Rect.fromLTWH(0, 80, 100, 20),
        ],
      );
      await tester.tapAt(const Offset(40, 30));
      await tester.tapAt(const Offset(40, 70));
      expect(taps, [0, 1]);

      controller.jumpTo(20);
      await tester.pump();
      final after = check(
        20,
        [-20, 20, 60],
        [
          const Rect.fromLTWH(0, 0, 100, 20),
          const Rect.fromLTWH(0, 20, 100, 40),
          const Rect.fromLTWH(0, 60, 100, 40),
        ],
      );
      expect(after, before);
      taps.clear();
      await tester.tapAt(const Offset(40, 10));
      await tester.tapAt(const Offset(40, 50));
      expect(taps, [0, 1]);
    } finally {
      semantics.dispose();
    }
  });
}
