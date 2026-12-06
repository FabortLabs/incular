import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final clip in [Clip.none, Clip.hardEdge]) {
    testWidgets('cover fit bounds input with $clip', (tester) async {
      final events = <(String, Offset)>[];
      await tester.pumpWidget(
        _scene(
          behind: (event) => events.add(('behind', event.localPosition)),
          fit: BoxFit.cover,
          clip: clip,
          child: Listener(
            behavior: HitTestBehavior.opaque,
            onPointerDown: (event) => events.add(('fit', event.localPosition)),
            child: const SizedBox(width: 80, height: 40),
          ),
        ),
      );
      for (final x in [25.0, 40.0, 55.0, 80.0, 95.0]) {
        await tester.tapAt(Offset(x, 40));
      }
      expect(events, [
        ('behind', const Offset(25, 40)),
        ('fit', const Offset(20, 20)),
        ('fit', const Offset(35, 20)),
        ('behind', const Offset(80, 40)),
        ('behind', const Offset(95, 40)),
      ]);
    });
  }

  testWidgets('fit defers the inner hit to a translated child', (tester) async {
    final events = <(String, Offset)>[];
    await tester.pumpWidget(
      _scene(
        behind: (event) => events.add(('behind', event.localPosition)),
        fit: BoxFit.contain,
        clip: Clip.none,
        child: Transform.translate(
          offset: const Offset(-8, 0),
          child: Listener(
            behavior: HitTestBehavior.opaque,
            onPointerDown: (event) => events.add(('fit', event.localPosition)),
            child: const SizedBox(width: 20, height: 40),
          ),
        ),
      ),
    );
    for (final x in [41.0, 42.0, 45.0, 55.0, 62.0]) {
      await tester.tapAt(Offset(x, 40));
    }
    expect(events, [
      ('behind', const Offset(41, 40)),
      ('fit', const Offset(0, 20)),
      ('fit', const Offset(3, 20)),
      ('fit', const Offset(13, 20)),
      ('behind', const Offset(62, 40)),
    ]);
  });
}

Widget _scene({
  required PointerDownEventListener behind,
  required BoxFit fit,
  required Clip clip,
  required Widget child,
}) => Directionality(
  textDirection: TextDirection.ltr,
  child: Align(
    alignment: Alignment.topLeft,
    child: SizedBox(
      width: 120,
      height: 80,
      child: Stack(
        children: [
          Listener(
            behavior: HitTestBehavior.opaque,
            onPointerDown: behind,
            child: const SizedBox.expand(),
          ),
          Positioned(
            left: 40,
            top: 20,
            width: 40,
            height: 40,
            child: FittedBox(fit: fit, clipBehavior: clip, child: child),
          ),
        ],
      ),
    ),
  ),
);
