import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:widget_preview_scaffold/src/split.dart';

void main() {
  testWidgets(
    'Preview split uses exact pane fractions and full-width drag deltas',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1012, 600);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);

      const previewKey = ValueKey<String>('preview pane');
      const inspectorKey = ValueKey<String>('inspector pane');
      final split = SplitPane(
        axis: Axis.horizontal,
        initialFractions: const [0.7, 0.3],
        children: const [
          SizedBox(height: 100, key: previewKey),
          SizedBox(height: 100, key: inspectorKey),
        ],
      );
      await tester.pumpWidget(
        Directionality(textDirection: TextDirection.ltr, child: split),
      );
      final preview = find.byKey(previewKey);
      final inspector = find.byKey(inspectorKey);
      expect(tester.getRect(preview), const Rect.fromLTWH(0, 0, 700, 600));
      final initial = tester.getRect(inspector);
      expect(initial.left, closeTo(712, 0.0001));
      expect(initial.top, 0);
      expect(initial.width, closeTo(300, 0.0001));
      expect(initial.height, 600);

      await tester.dragFrom(const Offset(706, 300), const Offset(100, 0));
      await tester.pump();
      final moved = tester.getRect(inspector);
      final shift = 100 * 1000 / 1012;
      expect(moved.left, closeTo(712 + shift, 0.0001));
      expect(moved.width, closeTo(300 - shift, 0.0001));

      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(
        Directionality(textDirection: TextDirection.ltr, child: split),
      );
      expect(tester.getRect(inspector), initial);
    },
  );
}
