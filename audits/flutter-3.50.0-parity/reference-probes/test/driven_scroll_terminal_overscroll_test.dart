import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class DriveBeyondEdge extends Simulation {
  @override
  double x(double time) => 410 * (time / 0.1).clamp(0.0, 1.0);

  @override
  double dx(double time) => 4100;

  @override
  bool isDone(double time) => time >= 0.1;
}

void main() {
  for (final milliseconds in [99, 100]) {
    testWidgets('Overscroll reports activity velocity at ${milliseconds}ms', (
      tester,
    ) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      final notifications = <OverscrollNotification>[];
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: NotificationListener<ScrollNotification>(
            onNotification: (event) {
              if (event is OverscrollNotification) notifications.add(event);
              return false;
            },
            child: ListView(
              physics: const ClampingScrollPhysics(),
              controller: controller,
              children: List.generate(10, (_) => const SizedBox(height: 100)),
            ),
          ),
        ),
      );
      final position = controller.position as ScrollPositionWithSingleContext;
      expect(position.maxScrollExtent, 400);
      position.beginActivity(
        DrivenScrollActivity.simulation(
          position,
          DriveBeyondEdge(),
          vsync: position.context.vsync,
        ),
      );
      await tester.pump();
      expect(position.pixels, 0);
      await tester.pump(Duration(milliseconds: milliseconds));
      expect(position.pixels, 400);
      expect(notifications, hasLength(1));
      final overscroll = notifications.single;
      expect(
        overscroll.overscroll,
        closeTo(milliseconds == 100 ? 10 : 5.9, 1e-8),
      );
      expect(overscroll.velocity, milliseconds == 100 ? 0 : 4100);
    });
  }
}
