import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Widget view(Widget header, {ScrollController? controller}) => Directionality(
  textDirection: TextDirection.ltr,
  child: CustomScrollView(
    controller: controller,
    slivers: [
      header,
      SliverFixedExtentList.builder(
        itemExtent: 50,
        itemCount: 100,
        itemBuilder: (_, index) => const SizedBox.expand(),
      ),
    ],
  ),
);

void main() {
  testWidgets('A preferred size inside the header range is not forced to max', (
    tester,
  ) async {
    const key = ValueKey('child');
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      view(
        const SliverResizingHeader(
          minExtentPrototype: SizedBox(height: 100),
          maxExtentPrototype: SizedBox(height: 300),
          child: SizedBox(key: key, height: 150),
        ),
        controller: scroll,
      ),
    );
    final render = tester.renderObject<RenderSliver>(
      find.byType(SliverResizingHeader),
    );
    for (final (offset, actual) in [(0.0, 150.0), (200.0, 100.0)]) {
      if (offset != 0) {
        scroll.jumpTo(offset);
        await tester.pumpAndSettle();
      }
      expect(tester.getSize(find.byKey(key)), Size(800, actual));
      expect(render.geometry!.scrollExtent, 300);
      expect(render.geometry!.paintExtent, actual);
      expect(render.geometry!.layoutExtent, actual);
      expect(render.geometry!.maxPaintExtent, actual);
      expect(render.geometry!.maxScrollObstructionExtent, 100);
    }
  });

  testWidgets('The maximum prototype measures against the live cross axis', (
    tester,
  ) async {
    const key = ValueKey('child');
    final measure = GlobalKey();
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpWidget(
      view(
        SliverResizingHeader(
          maxExtentPrototype: LayoutBuilder(
            key: measure,
            builder: (_, constraints) =>
                SizedBox(height: constraints.maxWidth / 4),
          ),
          child: const SizedBox.expand(key: key),
        ),
      ),
    );
    for (final width in [800.0, 600.0, 400.0]) {
      tester.view.physicalSize = ui.Size(width, 600);
      await tester.pumpAndSettle();
      expect(tester.getSize(find.byKey(key)), Size(width, width / 4));
      final prototype =
          measure.currentContext!.findRenderObject()! as RenderBox;
      expect(prototype.size, Size(width, width / 4));
    }
  });

  testWidgets('The default dry maximum tracks a rebuilt child', (tester) async {
    final desired = ValueNotifier<double>(300);
    addTearDown(desired.dispose);
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    final key = GlobalKey();
    await tester.pumpWidget(
      view(
        SliverResizingHeader(
          child: ValueListenableBuilder<double>(
            valueListenable: desired,
            builder: (_, height, _) => SizedBox(key: key, height: height),
          ),
        ),
        controller: scroll,
      ),
    );
    final render = key.currentContext!.findRenderObject();
    expect(tester.getSize(find.byKey(key)).height, 300);
    for (final height in [500.0, 180.0]) {
      desired.value = height;
      await tester.pumpAndSettle();
      expect(key.currentContext!.findRenderObject(), same(render));
      expect(tester.getSize(find.byKey(key)).height, height);
    }
    scroll.jumpTo(179);
    await tester.pumpAndSettle();
    expect(tester.getSize(find.byKey(key)).height, 1);
  });
}
