import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';

void registerInitial(SchedulerBinding scheduler, FrameCallback callback) {
  scheduler.scheduleFrameCallback(callback);
}

void rescheduleFromInside(SchedulerBinding scheduler, FrameCallback callback) {
  scheduler.scheduleFrameCallback(callback, rescheduling: true);
}

void main() {
  testWidgets('synchronous rescheduling keeps its original callback registration', (tester) async {
    final scheduler = tester.binding;
    final reports = <FlutterErrorDetails>[];
    final errorHandler = FlutterError.onError;
    var microtaskRejected = false;
    var followingRan = false;
    var microtaskRejectedAfterFirstPump = false;
    var followingRanAfterFirstPump = true;
    var reportsAfterFirstPump = -1;
    FlutterError.onError = reports.add;
    try {
      registerInitial(scheduler, (_) {
        rescheduleFromInside(scheduler, (_) => throw StateError('rescheduled callback failed'));
        scheduler.scheduleFrameCallback((_) => followingRan = true);
        scheduleMicrotask(() {
          try {
            scheduler.scheduleFrameCallback((_) {}, rescheduling: true, scheduleNewFrame: false);
          } on FlutterError {
            microtaskRejected = true;
          }
        });
      });
      await tester.pump();
      microtaskRejectedAfterFirstPump = microtaskRejected;
      followingRanAfterFirstPump = followingRan;
      reportsAfterFirstPump = reports.length;
      await tester.pump();
    } finally {
      FlutterError.onError = errorHandler;
    }

    expect(microtaskRejectedAfterFirstPump, isTrue);
    expect(followingRanAfterFirstPump, isFalse);
    expect(reportsAfterFirstPump, 0);
    expect(followingRan, isTrue);
    expect(reports, hasLength(1));
    expect(reports.single.exceptionAsString(), contains('rescheduled callback failed'));
    final diagnostics = reports.single.informationCollector!().map((node) => node.toStringDeep()).join('\n');
    expect(diagnostics, contains('registerInitial'));
    expect(diagnostics, isNot(contains('rescheduleFromInside')));
  });
}
