import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('projective trackpad listeners retain the start hit transform', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 2.5;
    tester.view.physicalSize = const Size(2000, 1500);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final events = <PointerEvent>[];
    await tester.pumpWidget(
      Align(
        alignment: Alignment.topLeft,
        child: Transform(
          transform: Matrix4.identity()..setEntry(3, 1, 0.01),
          child: Listener(
            behavior: HitTestBehavior.opaque,
            onPointerPanZoomStart: events.add,
            onPointerPanZoomUpdate: events.add,
            onPointerPanZoomEnd: events.add,
            child: const SizedBox.square(dimension: 100),
          ),
        ),
      ),
    );
    ui.PointerData sample(
      ui.PointerChange change,
      double x,
      double y, {
      double panX = 0,
      double panY = 0,
      double panDeltaX = 0,
      double panDeltaY = 0,
    }) => ui.PointerData(
      viewId: tester.view.viewId,
      pointerIdentifier: 11,
      device: 25,
      kind: ui.PointerDeviceKind.trackpad,
      change: change,
      physicalX: x,
      physicalY: y,
      panX: panX,
      panY: panY,
      panDeltaX: panDeltaX,
      panDeltaY: panDeltaY,
      scale: 1.2,
      rotation: 0.23,
    );
    final start = sample(ui.PointerChange.panZoomStart, 50, 50);
    final update = sample(
      ui.PointerChange.panZoomUpdate,
      350,
      150,
      panX: 40,
      panY: 30,
      panDeltaX: 10,
      panDeltaY: -15,
    );
    final end = sample(ui.PointerChange.panZoomEnd, 375, 137.5);
    tester.binding.platformDispatcher.onPointerDataPacket!(
      ui.PointerDataPacket(data: [start, update, end]),
    );
    expect(events, hasLength(3));
    expect(events.first, isA<PointerPanZoomStartEvent>());
    expect(events.last, isA<PointerPanZoomEndEvent>());
    final movement = events[1] as PointerPanZoomUpdateEvent;
    void near(Offset actual, Offset expected) {
      expect(actual.dx, closeTo(expected.dx, 0.00001));
      expect(actual.dy, closeTo(expected.dy, 0.00001));
    }

    near(events.first.localPosition, const Offset(25, 25));
    expect(movement.position, const Offset(140, 60));
    near(movement.localPosition, const Offset(350, 150));
    expect(movement.pan, const Offset(16, 12));
    expect(movement.panDelta, const Offset(4, -6));
    const localPan = Offset(16 / 0.88, 12 / 0.88);
    near(movement.localPan, localPan);
    near(movement.localPanDelta, localPan - const Offset(12 / 0.82, 18 / 0.82));
    near(events.last.localPosition, const Offset(150 / 0.45, 55 / 0.45));
    expect(movement.scale, 1.2);
    expect(movement.rotation, 0.23);
  });
}
