import 'package:flutter/animation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'an animated opacity refreshes its semantic children when reattached',
    () {
      final controller = AnimationController(vsync: const TestVSync());
      final owner = PipelineOwner();
      final label = RenderParagraph(
        const TextSpan(text: 'child'),
        textDirection: TextDirection.ltr,
      );
      final opacity = RenderAnimatedOpacity(opacity: controller, child: label);
      int semanticChildren() {
        var count = 0;
        opacity.visitChildrenForSemantics((_) => count++);
        return count;
      }

      expect(semanticChildren(), 0);
      controller.value = 1;
      expect(semanticChildren(), 0);
      owner.rootNode = opacity;
      expect(semanticChildren(), 1);

      owner.rootNode = null;
      controller.value = 0;
      expect(semanticChildren(), 1);
      owner.rootNode = opacity;
      expect(semanticChildren(), 0);

      owner.rootNode = null;
      opacity.child = null;
      opacity.dispose();
      label.dispose();
      owner.dispose();
      controller.dispose();
    },
  );
}
