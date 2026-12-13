import 'package:flutter/painting.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'a ratio-only update replaces the physical root transform immediately',
    () {
      const logicalSize = Size(20, 20);
      final logical = BoxConstraints.tight(logicalSize);
      ViewConfiguration configuration(double ratio) => ViewConfiguration(
        logicalConstraints: logical,
        physicalConstraints: logical * ratio,
        devicePixelRatio: ratio,
      );
      final child = RenderDecoratedBox(
        decoration: const BoxDecoration(color: Color(0xFF123456)),
      );
      final view = RenderView(
        view: binding.platformDispatcher.implicitView!,
        configuration: configuration(2),
        child: child,
      );
      final owner = PipelineOwner()..rootNode = view;
      view.prepareInitialFrame();
      owner.flushLayout();
      final first = view.debugLayer;
      expect(view.paintBounds, Offset.zero & const Size(40, 40));

      view.configuration = configuration(2);
      expect(view.debugLayer, same(first));
      view.configuration = configuration(5);
      expect(view.debugLayer, isNot(same(first)));
      expect(view.paintBounds, Offset.zero & const Size(100, 100));

      owner.flushLayout();
      expect(view.child, same(child));
      expect(child.size, logicalSize);
      final hit = HitTestResult();
      view.hitTest(hit, position: const Offset(19, 19));
      expect(hit.path.map((entry) => entry.target), contains(child));

      owner.rootNode = null;
      view.child = null;
      view.dispose();
      child.dispose();
      owner.dispose();
    },
  );
}
