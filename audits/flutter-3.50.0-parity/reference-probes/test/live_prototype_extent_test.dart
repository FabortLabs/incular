import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final kind in ['raw', 'box', 'raw reorderable', 'box reorderable']) {
    testWidgets('$kind measures its prototype without hitting or painting it', (
      tester,
    ) async {
      addTearDown(tester.view.reset);
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(200, 120);
      final controller = ScrollController();
      addTearDown(controller.dispose);
      final measuredWidths = <double>[];
      int prototypeTaps = 0;
      int rowTaps = 0;
      const prototypeKey = ValueKey('prototype');
      final prototype = LayoutBuilder(
        key: prototypeKey,
        builder: (_, constraints) {
          final width = constraints.maxWidth;
          measuredWidths.add(width);
          expect(constraints.minHeight, 0);
          expect(constraints.maxHeight, double.infinity);
          return GestureDetector(
            onTap: () => prototypeTaps++,
            child: ColoredBox(
              color: const Color(0xfffd08b0),
              child: SizedBox(height: width / 4),
            ),
          );
        },
      );
      Widget row(BuildContext context, int index) => GestureDetector(
        key: ValueKey(index),
        behavior: HitTestBehavior.opaque,
        onTap: () => rowTaps++,
        child: const ColoredBox(
          color: Color(0xff07772c),
          child: SizedBox(height: 1),
        ),
      );
      final Widget body = switch (kind) {
        'raw' => CustomScrollView(
          controller: controller,
          slivers: [
            SliverPrototypeExtentList.builder(
              prototypeItem: prototype,
              itemCount: 12,
              itemBuilder: row,
            ),
          ],
        ),
        'box' => ListView.builder(
          controller: controller,
          prototypeItem: prototype,
          itemCount: 12,
          itemBuilder: row,
        ),
        'raw reorderable' => CustomScrollView(
          controller: controller,
          slivers: [
            SliverReorderableList(
              prototypeItem: prototype,
              itemCount: 12,
              itemBuilder: row,
              onReorderItem: (_, _) {},
            ),
          ],
        ),
        _ => ReorderableList(
          controller: controller,
          prototypeItem: prototype,
          itemCount: 12,
          itemBuilder: row,
          onReorderItem: (_, _) {},
        ),
      };
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xff000000),
          pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
            settings: settings,
            pageBuilder: (context, animation, secondaryAnimation) =>
                builder(context),
            transitionDuration: Duration.zero,
          ),
          home: body,
        ),
      );
      for (final (width, extent) in [(200.0, 50.0), (320.0, 80.0)]) {
        tester.view.physicalSize = Size(width, 120);
        await tester.pump();
        expect(
          tester.getRect(find.byKey(const ValueKey(1))),
          Rect.fromLTWH(0, extent, width, extent),
        );
        expect(controller.position.maxScrollExtent, 12 * extent - 120);
        expect(find.byKey(prototypeKey).hitTestable(), findsNothing);
      }
      await tester.tapAt(const Offset(12, 12));
      expect(rowTaps, 1);
      expect(prototypeTaps, 0);
      expect(measuredWidths, [200, 320]);
    });
  }
}
