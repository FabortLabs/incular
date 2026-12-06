import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a follower leaves nested transformed hits to its child', (
    tester,
  ) async {
    final link = LayerLink();
    final events = <(String, Offset)>[];
    Widget scene(bool linked, bool showWhenUnlinked) => Directionality(
      textDirection: TextDirection.ltr,
      child: Align(
        alignment: Alignment.topLeft,
        child: SizedBox(
          width: 150,
          height: 90,
          child: Stack(
            children: [
              Listener(
                behavior: HitTestBehavior.opaque,
                onPointerDown: (event) =>
                    events.add(('behind', event.localPosition)),
                child: const SizedBox.expand(),
              ),
              if (linked)
                Positioned(
                  key: const ValueKey('target placement'),
                  left: 75,
                  top: 20,
                  child: CompositedTransformTarget(
                    link: link,
                    child: const SizedBox.square(dimension: 20),
                  ),
                ),
              Positioned(
                key: const ValueKey('follower placement'),
                left: 20,
                top: 35,
                child: CompositedTransformFollower(
                  link: link,
                  offset: const Offset(4, 3),
                  showWhenUnlinked: showWhenUnlinked,
                  child: Transform.translate(
                    offset: const Offset(24, 0),
                    child: Listener(
                      behavior: HitTestBehavior.opaque,
                      onPointerDown: (event) =>
                          events.add(('follower', event.localPosition)),
                      child: const SizedBox.square(dimension: 20),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );

    await tester.pumpWidget(scene(true, false));
    for (final point in const [
      Offset(98, 34),
      Offset(103, 34),
      Offset(104, 34),
      Offset(123, 34),
      Offset(46, 40),
    ]) {
      await tester.tapAt(point);
    }
    expect(events, [
      ('behind', const Offset(98, 34)),
      ('follower', const Offset(0, 11)),
      ('follower', const Offset(1, 11)),
      ('behind', const Offset(123, 34)),
      ('behind', const Offset(46, 40)),
    ]);

    events.clear();
    await tester.pumpWidget(scene(false, true));
    await tester.tapAt(const Offset(46, 40));
    await tester.tapAt(const Offset(104, 34));
    expect(events, [
      ('follower', const Offset(2, 5)),
      ('behind', const Offset(104, 34)),
    ]);

    events.clear();
    await tester.pumpWidget(scene(false, false));
    await tester.tapAt(const Offset(46, 40));
    expect(events, [('behind', const Offset(46, 40))]);
  });
}
