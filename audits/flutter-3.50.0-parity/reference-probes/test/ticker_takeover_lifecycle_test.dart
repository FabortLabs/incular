import 'dart:async';

import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('an active destination cannot overwrite either ticker run', (
    tester,
  ) async {
    final List<Duration> destinationTicks = <Duration>[];
    final List<Duration> donorTicks = <Duration>[];
    final Ticker destination = Ticker(destinationTicks.add);
    final Ticker donor = Ticker(donorTicks.add);
    addTearDown(destination.dispose);
    addTearDown(donor.dispose);
    bool firstCompleted = false;
    bool secondCompleted = false;
    unawaited(destination.start().then<void>((_) => firstCompleted = true));
    unawaited(donor.start().then<void>((_) => secondCompleted = true));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));

    expect(() => destination.absorbTicker(donor), throwsAssertionError);
    expect(destination.isActive, isTrue);
    expect(donor.isActive, isTrue);
    expect(tester.binding.transientCallbackCount, 2);
    await tester.pump(const Duration(milliseconds: 16));
    destination.stop();
    donor.stop();
    await tester.pump();
    expect(firstCompleted, isTrue);
    expect(secondCompleted, isTrue);
    final Iterable<Duration> expected = <int>[
      0,
      16,
      32,
    ].map((int ms) => Duration(milliseconds: ms));
    expect(destinationTicks, expected);
    expect(donorTicks, expected);
    expect(tester.binding.transientCallbackCount, 0);
  });

  testWidgets('an idle destination takes the donor timeline and future', (
    tester,
  ) async {
    final List<Duration> destinationTicks = <Duration>[];
    final List<Duration> donorTicks = <Duration>[];
    final Ticker destination = Ticker(destinationTicks.add);
    final Ticker donor = Ticker(donorTicks.add);
    bool absorbed = false;
    addTearDown(destination.dispose);
    addTearDown(() {
      if (!absorbed) donor.dispose();
    });
    bool completed = false;
    unawaited(donor.start().then<void>((_) => completed = true));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));

    destination.absorbTicker(donor);
    absorbed = true;
    expect(destination.isActive, isTrue);
    expect(completed, isFalse);
    expect(tester.binding.transientCallbackCount, 1);
    await tester.pump(const Duration(milliseconds: 16));
    expect(donorTicks, <Duration>[
      Duration.zero,
      const Duration(milliseconds: 16),
    ]);
    expect(destinationTicks, <Duration>[const Duration(milliseconds: 32)]);
    destination.stop();
    await tester.pump();
    expect(completed, isTrue);
    expect(tester.binding.transientCallbackCount, 0);
  });
}
