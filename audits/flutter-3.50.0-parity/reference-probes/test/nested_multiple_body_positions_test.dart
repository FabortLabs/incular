import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('outer commands reach both mounted inner positions', (tester) async {
    final key = GlobalKey<NestedScrollViewState>();
    final outer = ScrollController();
    final embedded = ScrollController();
    addTearDown(outer.dispose);
    addTearDown(embedded.dispose);

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: NestedScrollView(
          key: key,
          controller: outer,
          headerSliverBuilder: (_, _) => const [
            SliverToBoxAdapter(child: SizedBox(height: 120)),
          ],
          body: Row(
            children: [
              for (final height in [1200.0, 1600.0])
                Expanded(
                  child: ListView(
                    primary: true,
                    children: [
                      if (height == 1200)
                        SizedBox(
                          height: 180,
                          child: ListView(
                            controller: embedded,
                            primary: false,
                            children: const [SizedBox(height: 600)],
                          ),
                        ),
                      SizedBox(height: height),
                    ],
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    final bodies = key.currentState!.innerController.positions.toList();
    expect(bodies, hasLength(2));
    // Seed independent known positions without dispatching a coordinated jump.
    bodies[0].correctPixels(70);
    bodies[1].correctPixels(140);
    embedded.position.correctPixels(45);
    expect(bodies.map((position) => position.pixels), [70, 140]);

    outer.jumpTo(60);
    expect(outer.offset, 60);
    expect(bodies.map((position) => position.pixels), [0, 0]);
    expect(embedded.offset, 45);
    await tester.pump();

    bodies[0].correctPixels(70);
    bodies[1].correctPixels(140);
    var completed = false;
    unawaited(
      outer
          .animateTo(120, duration: const Duration(milliseconds: 100), curve: Curves.linear)
          .then((_) { completed = true; }),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    expect(completed, isFalse);
    expect(outer.offset, 90);
    expect(bodies.map((position) => position.pixels), [35, 70]);
    await tester.pump(const Duration(milliseconds: 50));
    await tester.pumpAndSettle();
    expect(completed, isTrue);
    expect(outer.offset, 120);
    expect(bodies.map((position) => position.pixels), [0, 0]);

    bodies[0].correctPixels(45);
    bodies[1].correctPixels(75);
    completed = false;
    unawaited(
      outer
          .animateTo(120, duration: const Duration(milliseconds: 100), curve: Curves.linear)
          .then((_) { completed = true; }),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    expect(completed, isFalse);
    expect(outer.offset, 120);
    expect(bodies.map((position) => position.pixels), [22.5, 37.5]);
    await tester.pump(const Duration(milliseconds: 50));
    await tester.pumpAndSettle();
    expect(completed, isTrue);
    expect(bodies.map((position) => position.pixels), [0, 0]);
  });
}
