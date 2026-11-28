import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'empty expanding SizedBox has finite measured size and zero intrinsics',
    (tester) async {
      Widget scene(Widget child) => Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 180, maxHeight: 90),
            child: child,
          ),
        ),
      );
      const key = ValueKey<String>('expanding');
      await tester.pumpWidget(scene(const SizedBox.expand(key: key)));
      final finder = find.byKey(key);
      final box = tester.renderObject<RenderConstrainedBox>(finder);
      const loose = BoxConstraints(maxWidth: 180, maxHeight: 90);
      expect(box.size, const Size(180, 90));
      expect(box.getDryLayout(loose), box.size);
      expect(box.getMinIntrinsicWidth(90), 0);
      expect(box.getMaxIntrinsicWidth(90), 0);
      expect(box.getMinIntrinsicHeight(180), 0);
      expect(box.getMaxIntrinsicHeight(180), 0);

      await tester.pumpWidget(
        scene(const SizedBox(key: key, width: 40, height: double.infinity)),
      );
      expect(tester.renderObject<RenderConstrainedBox>(finder), same(box));
      expect(box.size, const Size(40, 90));
      expect(box.getDryLayout(loose), box.size);
      expect(box.getMinIntrinsicWidth(90), 40);
      expect(box.getMaxIntrinsicHeight(180), 0);
    },
  );
}
