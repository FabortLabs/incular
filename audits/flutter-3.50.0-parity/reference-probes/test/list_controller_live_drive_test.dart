import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('replacing only the controller keeps the original drive alive', (
    tester,
  ) async {
    final handoff = <(String, double, bool)>[];
    final first = ScrollController(
      onDetach: (position) {
        handoff.add((
          'detach',
          position.pixels,
          position.isScrollingNotifier.value,
        ));
      },
    );
    final next = ScrollController(
      onAttach: (position) {
        handoff.add((
          'attach',
          position.pixels,
          position.isScrollingNotifier.value,
        ));
      },
    );
    addTearDown(first.dispose);
    addTearDown(next.dispose);
    final starts = <double>[];
    final updates = <double>[];
    final ends = <double>[];
    Widget scene(ScrollController controller) => Directionality(
      textDirection: TextDirection.ltr,
      child: NotificationListener<ScrollNotification>(
        onNotification: (note) {
          if (note is ScrollStartNotification) starts.add(note.metrics.pixels);
          if (note is ScrollUpdateNotification)
            updates.add(note.metrics.pixels);
          if (note is ScrollEndNotification) ends.add(note.metrics.pixels);
          return false;
        },
        child: ListView(
          key: const ValueKey('retained list'),
          controller: controller,
          children: const [SizedBox(height: 3000)],
        ),
      ),
    );

    await tester.pumpWidget(scene(first));
    final position = first.position;
    var completed = false;
    first
        .animateTo(
          400,
          duration: const Duration(seconds: 1),
          curve: Curves.linear,
        )
        .then((_) {
          completed = true;
        });
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    expect(first.offset, 100);
    expect(completed, isFalse);
    await tester.pumpWidget(scene(next));
    expect(first.hasClients, isFalse);
    expect(next.position, same(position));
    expect(next.offset, 100);
    expect(handoff, [('detach', 100, true), ('attach', 100, true)]);
    expect(completed, isFalse);
    expect(ends, isEmpty);
    await tester.pump(const Duration(milliseconds: 250));
    expect(next.offset, 200);
    expect(completed, isFalse);
    await tester.pump(const Duration(milliseconds: 500));
    expect(next.offset, 400);
    await tester.pump(const Duration(milliseconds: 1));
    expect(completed, isTrue);
    expect(starts, [0]);
    expect(updates, [100, 200, 400]);
    expect(ends, [400]);
  });
}
