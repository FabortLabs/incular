import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('an internally owned transform survives a viewer rebuild', (
    tester,
  ) async {
    final key = GlobalKey();
    late Rect scene;
    Widget build({required bool panEnabled}) => Center(
      child: SizedBox(
        width: 200,
        height: 200,
        child: InteractiveViewer.builder(
          key: key,
          boundaryMargin: const EdgeInsets.all(double.infinity),
          panEnabled: panEnabled,
          builder: (context, viewport) {
            scene = Rect.fromLTRB(
              viewport.point0.x,
              viewport.point0.y,
              viewport.point2.x,
              viewport.point2.y,
            );
            return const SizedBox(width: 1000, height: 1000);
          },
        ),
      ),
    );

    await tester.pumpWidget(build(panEnabled: true));
    expect(scene, const Rect.fromLTWH(0, 0, 200, 200));
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(find.byKey(key)));
    await tester.sendEventToBinding(
      PointerScrollEvent(
        kind: PointerDeviceKind.mouse,
        position: tester.getCenter(find.byKey(key)),
        scrollDelta: const Offset(0, -100),
      ),
    );
    await tester.pump();
    final zoomed = scene;
    expect(zoomed.left, moreOrLessEquals(39.34693402873665));
    expect(zoomed.width, moreOrLessEquals(121.3061319425267));
    final state = key.currentState;
    await tester.pumpWidget(build(panEnabled: false));
    expect(key.currentState, same(state));
    expect(scene, zoomed);
    await mouse.removePointer();
  });

  testWidgets('an active fling continues across a viewer rebuild', (
    tester,
  ) async {
    final key = GlobalKey();
    final controller = TransformationController();
    addTearDown(controller.dispose);
    Widget build({required double scaleFactor}) => Center(
      child: InteractiveViewer(
        key: key,
        transformationController: controller,
        boundaryMargin: const EdgeInsets.all(double.infinity),
        scaleFactor: scaleFactor,
        child: const SizedBox(width: 200, height: 200),
      ),
    );
    await tester.pumpWidget(build(scaleFactor: 200));
    await tester.fling(find.byKey(key), const Offset(0, -100), 3000);
    await tester.pump();
    final atRelease = controller.value.getTranslation().y;
    expect(atRelease, lessThan(0));
    final state = key.currentState;
    await tester.pumpWidget(build(scaleFactor: 100));
    expect(key.currentState, same(state));
    await tester.pump(const Duration(milliseconds: 20));
    expect(controller.value.getTranslation().y, lessThan(atRelease));
    await tester.pumpAndSettle();
    final settled = controller.value.getTranslation().y;
    await tester.pump(const Duration(seconds: 10));
    expect(controller.value.getTranslation().y, settled);
  });
}
