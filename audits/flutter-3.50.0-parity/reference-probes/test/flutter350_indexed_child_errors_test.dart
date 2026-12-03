import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Widget host(Widget child) => Directionality(
  textDirection: TextDirection.ltr,
  child: Center(child: SizedBox(width: 400, height: 160, child: child)),
);

void main() {
  testWidgets('Grid builder error keeps its slot before genuine exhaustion', (
    tester,
  ) async {
    final calls = <int>[];
    await tester.pumpWidget(
      host(
        GridView.builder(
          gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
            crossAxisCount: 4,
          ),
          itemBuilder: (context, index) {
            calls.add(index);
            return switch (index) {
              1 => throw StateError('grid callback failed'),
              3 => null,
              _ => Text('Item $index'),
            };
          },
        ),
      ),
    );
    expect(tester.takeException(), isA<StateError>());
    expect(find.byType(ErrorWidget), findsOneWidget);
    expect(
      tester.getTopLeft(find.text('Item 2')).dx -
          tester.getTopLeft(find.text('Item 0')).dx,
      200,
    );
    expect(calls, [0, 1, 2, 3]);
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(find.text('Item 2'), findsOneWidget);
  });

  testWidgets('Page builder error does not prevent visiting the later page', (
    tester,
  ) async {
    final controller = PageController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      host(
        PageView.builder(
          controller: controller,
          itemCount: 3,
          itemBuilder: (context, index) {
            if (index == 1) {
              throw StateError('page callback failed');
            }
            return Text('Item $index');
          },
        ),
      ),
    );
    expect(tester.takeException(), isNull);
    expect(find.text('Item 0'), findsOneWidget);
    controller.jumpToPage(1);
    await tester.pump();
    expect(controller.page, 1);
    expect(tester.takeException(), isA<StateError>());
    expect(find.byType(ErrorWidget), findsOneWidget);
    await tester.pump();
    expect(tester.takeException(), isNull);

    controller.jumpToPage(2);
    await tester.pump();
    expect(controller.page, 2);
    expect(find.text('Item 2'), findsOneWidget);
    expect(find.byType(ErrorWidget), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'Direct sliver grid keeps the failed tile before the optional end',
    (tester) async {
      final calls = <int>[];
      await tester.pumpWidget(
        host(
          CustomScrollView(
            slivers: [
              SliverGrid.builder(
                gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
                  crossAxisCount: 4,
                ),
                itemBuilder: (context, index) {
                  calls.add(index);
                  return switch (index) {
                    1 => throw StateError('direct sliver grid failed'),
                    3 => null,
                    _ => Text('Item $index'),
                  };
                },
              ),
            ],
          ),
        ),
      );
      expect(tester.takeException(), isA<StateError>());
      expect(find.byType(ErrorWidget), findsOneWidget);
      expect(calls, [0, 1, 2, 3]);
      expect(
        tester.getTopLeft(find.text('Item 2')).dx -
            tester.getTopLeft(find.text('Item 0')).dx,
        200,
      );
      await tester.pump();
      expect(tester.takeException(), isNull);
      expect(find.text('Item 2'), findsOneWidget);
    },
  );

  testWidgets(
    'Direct sliver fill keeps the failed page and can reach the next page',
    (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      await tester.pumpWidget(
        host(
          CustomScrollView(
            controller: controller,
            scrollDirection: Axis.horizontal,
            scrollCacheExtent: const ScrollCacheExtent.pixels(0),
            slivers: [
              SliverFillViewport(
                delegate: SliverChildBuilderDelegate((context, index) {
                  if (index == 1) {
                    throw StateError('direct sliver fill failed');
                  }
                  return Text('Item $index');
                }, childCount: 3),
              ),
            ],
          ),
        ),
      );
      expect(tester.takeException(), isNull);
      expect(find.text('Item 0'), findsOneWidget);
      expect(controller.position.maxScrollExtent, 800);

      controller.jumpTo(400);
      await tester.pump();
      expect(tester.takeException(), isA<StateError>());
      expect(find.byType(ErrorWidget), findsOneWidget);
      await tester.pump();
      expect(tester.takeException(), isNull);

      controller.jumpTo(800);
      await tester.pump();
      expect(find.byType(ErrorWidget), findsNothing);
      expect(find.text('Item 2'), findsOneWidget);
      expect(tester.getTopLeft(find.text('Item 2')).dx, 200);
      expect(tester.takeException(), isNull);
    },
  );
}
