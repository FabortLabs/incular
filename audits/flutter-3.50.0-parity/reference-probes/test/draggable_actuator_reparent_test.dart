import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a retained sheet obeys only its current reset actuator', (
    tester,
  ) async {
    final controller = DraggableScrollableController();
    addTearDown(controller.dispose);
    final sheetKey = GlobalKey();
    final actuatorA = GlobalKey();
    final actuatorB = GlobalKey();
    late ScrollController inner;

    Widget sheet() => DraggableScrollableSheet(
      key: sheetKey,
      controller: controller,
      builder: (_, scroll) {
        inner = scroll;
        return ListView.builder(
          controller: scroll,
          itemExtent: 50,
          itemCount: 100,
          itemBuilder: (_, _) => const SizedBox(),
        );
      },
    );

    Widget branch(Key resetContext, bool ownsSheet) =>
        DraggableScrollableActuator(
          child: Stack(
            children: [
              SizedBox(key: resetContext),
              if (ownsSheet) Positioned.fill(child: sheet()),
            ],
          ),
        );

    Widget scene(int location) => Directionality(
      textDirection: TextDirection.ltr,
      child: Stack(
        children: [
          Positioned.fill(child: branch(actuatorA, location == 0)),
          Positioned.fill(child: branch(actuatorB, location == 2)),
          if (location == 1) Positioned.fill(child: sheet()),
        ],
      ),
    );

    Future<void> mount(int location) async {
      await tester.pumpWidget(scene(location));
      await tester.pumpAndSettle();
    }

    bool reset(GlobalKey trigger) =>
        DraggableScrollableActuator.reset(trigger.currentContext!);

    await mount(0);
    final element = sheetKey.currentContext;
    controller.jumpTo(.7);
    await tester.pumpAndSettle();
    inner.jumpTo(100);
    await tester.pumpAndSettle();

    // Both scopes stay mounted; the middle location has no actuator.
    await mount(1);
    expect(identical(sheetKey.currentContext, element), true);
    expect(controller.size, closeTo(.7, 1e-9));
    expect(inner.offset, 100);
    controller.jumpTo(.8);
    await tester.pumpAndSettle();
    // The mounted InheritedNotifier acknowledges the request even
    // without a sheet; the sheet's geometry is the observation.
    expect(reset(actuatorA), true);
    await tester.pumpAndSettle();
    expect(controller.size, closeTo(.8, 1e-9));
    expect(inner.offset, 100);

    await mount(2);
    expect(identical(sheetKey.currentContext, element), true);
    expect(controller.size, closeTo(.8, 1e-9));
    expect(inner.offset, 100);
    expect(reset(actuatorA), true);
    await tester.pumpAndSettle();
    expect(controller.size, closeTo(.8, 1e-9));
    expect(inner.offset, 100);
    expect(reset(actuatorB), true);
    await tester.pumpAndSettle();
    expect(controller.size, .5);
    expect(inner.offset, 0);
    expect(
      reset(actuatorB),
      true,
      reason: 'a listener can be notified even at its initial size',
    );
    await tester.pumpAndSettle();
    expect(controller.size, .5);
  });
}
