import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final axis in Axis.values) {
    testWidgets('single child keeps its pixels on controller handoff: $axis', (
      WidgetTester tester,
    ) async {
      final first = ScrollController(initialScrollOffset: 72);
      final second = ScrollController(initialScrollOffset: 450);
      addTearDown(first.dispose);
      addTearDown(second.dispose);
      const content = ValueKey('content');

      Widget scene(ScrollController? controller, {int generation = 0}) {
        return Directionality(
          textDirection: TextDirection.ltr,
          child: SingleChildScrollView(
            key: ValueKey(generation),
            controller: controller,
            scrollDirection: axis,
            child: SizedBox(
              key: content,
              width: axis == Axis.horizontal ? 2000 : 800,
              height: axis == Axis.vertical ? 2000 : 600,
            ),
          ),
        );
      }

      void checkPixels(double pixels) {
        final topLeft = tester.getTopLeft(find.byKey(content));
        expect(
          topLeft,
          axis == Axis.vertical ? Offset(0, -pixels) : Offset(-pixels, 0),
        );
      }

      await tester.pumpWidget(scene(first));
      final render = tester.renderObject(find.byKey(content));
      final position = first.position;
      checkPixels(72);
      first.jumpTo(208);
      await tester.pump();
      checkPixels(208);

      await tester.pumpWidget(scene(second));
      expect(first.hasClients, isFalse);
      expect(second.position, same(position));
      expect(second.offset, 208);
      expect(tester.renderObject(find.byKey(content)), same(render));
      checkPixels(208);

      second.jumpTo(244);
      await tester.pump();
      checkPixels(244);
      await tester.pumpWidget(scene(null));
      expect(second.hasClients, isFalse);
      expect(tester.renderObject(find.byKey(content)), same(render));
      checkPixels(244);
      await tester.pumpWidget(scene(second));
      expect(second.offset, 244);
      checkPixels(244);

      await tester.pumpWidget(scene(second, generation: 1));
      expect(tester.renderObject(find.byKey(content)), isNot(same(render)));
      expect(second.offset, 450);
      checkPixels(450);
    });
  }

  testWidgets('controller handoff preserves an in-flight pixel animation', (
    WidgetTester tester,
  ) async {
    final events = <(String, double, bool)>[];
    final first = ScrollController(
      onDetach: (position) => events.add((
        'detach',
        position.pixels,
        position.isScrollingNotifier.value,
      )),
    );
    final replacement = ScrollController(
      initialScrollOffset: 450,
      onAttach: (position) => events.add((
        'attach',
        position.pixels,
        position.isScrollingNotifier.value,
      )),
    );
    addTearDown(first.dispose);
    addTearDown(replacement.dispose);
    const content = ValueKey('content');
    Widget scene(ScrollController controller) {
      return Directionality(
        textDirection: TextDirection.ltr,
        child: SingleChildScrollView(
          controller: controller,
          child: const SizedBox(key: content, width: 800, height: 2000),
        ),
      );
    }

    await tester.pumpWidget(scene(first));
    final position = first.position;
    var complete = false;
    first
        .animateTo(
          400,
          duration: const Duration(seconds: 1),
          curve: Curves.linear,
        )
        .then((_) => complete = true);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    expect(tester.getTopLeft(find.byKey(content)), const Offset(0, -100));

    await tester.pumpWidget(scene(replacement));
    expect(first.hasClients, isFalse);
    expect(replacement.position, same(position));
    expect(events, [('detach', 100.0, true), ('attach', 100.0, true)]);
    expect(complete, isFalse);
    expect(tester.getTopLeft(find.byKey(content)), const Offset(0, -100));
    await tester.pump(const Duration(milliseconds: 250));
    expect(tester.getTopLeft(find.byKey(content)), const Offset(0, -200));
    expect(complete, isFalse);
    await tester.pump(const Duration(milliseconds: 500));
    expect(tester.getTopLeft(find.byKey(content)), const Offset(0, -400));
    await tester.pump(const Duration(milliseconds: 1));
    expect(complete, isTrue);
  });
}
