import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _LifecycleTile extends StatefulWidget {
  const _LifecycleTile(this.events);

  final List<String> events;

  @override
  State<_LifecycleTile> createState() => _LifecycleTileState();
}

class _LifecycleTileState extends State<_LifecycleTile> {
  @override
  void initState() {
    super.initState();
    widget.events.add('init');
  }

  @override
  Widget build(BuildContext context) {
    widget.events.add('build');
    return const Text('tile 18');
  }

  @override
  void dispose() {
    widget.events.add('dispose');
    super.dispose();
  }
}

void main() {
  for (final byExtent in [false, true]) {
    testWidgets(
      'Only a replaced explicit child list rebuilds the old grid cache: $byExtent',
      (tester) async {
        final log = <int>[];
        List<Widget> children() => List.generate(
          40,
          (index) => Builder(
            builder: (_) {
              log.add(index);
              return Text('tile $index');
            },
          ),
        );
        Widget grid(int columns, List<Widget> children) => Directionality(
          textDirection: TextDirection.ltr,
          child: GridView(
            gridDelegate: byExtent
                ? SliverGridDelegateWithMaxCrossAxisExtent(
                    maxCrossAxisExtent: 800 / columns,
                  )
                : SliverGridDelegateWithFixedCrossAxisCount(
                    crossAxisCount: columns,
                  ),
            children: children,
          ),
        );
        for (final replace in [false, true]) {
          final original = children();
          await tester.pumpWidget(const SizedBox.shrink());
          log.clear();
          await tester.pumpWidget(grid(4, original));
          expect(log, List.generate(20, (index) => index));
          expect(tester.getSize(find.text('tile 4')), const Size(200, 200));
          log.clear();
          await tester.pumpWidget(grid(2, replace ? children() : original));
          expect(log, replace ? List.generate(20, (index) => index) : isEmpty);
          expect(tester.getSize(find.text('tile 3')), const Size(400, 400));
          expect(find.text('tile 4'), findsNothing);
          expect(find.text('tile 5', skipOffstage: false), findsOneWidget);
          expect(find.text('tile 6', skipOffstage: false), findsNothing);
        }
      },
    );
  }

  testWidgets(
    'Retained grid children still see changed inherited data and constraints',
    (tester) async {
      final directions = <TextDirection>[];
      final widths = <double>[];
      final children = List<Widget>.generate(
        12,
        (index) => switch (index) {
          4 => Builder(
            builder: (context) {
              directions.add(Directionality.of(context));
              return const Text('direction');
            },
          ),
          5 => LayoutBuilder(
            builder: (context, constraints) {
              widths.add(constraints.maxWidth);
              return const Text('width');
            },
          ),
          _ => const SizedBox(),
        },
      );
      Widget grid(int columns, TextDirection direction) => Directionality(
        textDirection: direction,
        child: GridView(
          gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
            crossAxisCount: columns,
            mainAxisExtent: 55,
          ),
          children: children,
        ),
      );
      await tester.pumpWidget(grid(4, TextDirection.ltr));
      final labels = ['direction', 'width'].map(find.text).toList();
      final before = labels.map(tester.element).toList();
      await tester.pumpWidget(grid(2, TextDirection.rtl));
      expect(labels.map(tester.element).toList(), before);
      expect(directions, [TextDirection.ltr, TextDirection.rtl]);
      expect(widths, [200, 400]);
      await tester.pumpWidget(grid(2, TextDirection.ltr));
      expect(directions, [
        TextDirection.ltr,
        TextDirection.rtl,
        TextDirection.ltr,
      ]);
      expect(widths, [200, 400]);
    },
  );

  testWidgets(
    'Only the replaced outgoing child rebuilds before cache eviction',
    (tester) async {
      final log = <int>[];
      Widget tile(int index) => Builder(
        builder: (_) {
          log.add(index);
          return Text('tile $index');
        },
      );
      final children = List<Widget>.generate(40, tile);
      Widget grid(int columns, List<Widget> children) => Directionality(
        textDirection: TextDirection.ltr,
        child: GridView.count(crossAxisCount: columns, children: children),
      );
      await tester.pumpWidget(grid(4, children));
      expect(log, List<int>.generate(20, (index) => index));
      log.clear();
      await tester.pumpWidget(
        grid(
          2,
          List<Widget>.of(children)
            ..[19] = tile(19)
            ..[39] = tile(39),
        ),
      );
      expect(log, [19]);
      expect(find.text('tile 19', skipOffstage: false), findsNothing);
    },
  );

  testWidgets(
    'A replaced child that reads Directionality still rebuilds once',
    (tester) async {
      final log = <int>[];
      Widget grid(int columns) => Directionality(
        textDirection: TextDirection.ltr,
        child: GridView.count(
          crossAxisCount: columns,
          children: List.generate(
            40,
            (index) => Builder(
              builder: (context) {
                expect(Directionality.of(context), TextDirection.ltr);
                log.add(index);
                return Text('tile $index');
              },
            ),
          ),
        ),
      );
      await tester.pumpWidget(grid(4));
      expect(log, List.generate(20, (index) => index));
      log.clear();
      await tester.pumpWidget(grid(2));
      expect(log, List.generate(20, (index) => index));
    },
  );

  testWidgets(
    'An outgoing replacement mounts and disposes without a layout build',
    (tester) async {
      final events = <String>[];
      final children = List<Widget>.generate(40, (i) => Text('tile $i'));
      Widget grid(int columns, List<Widget> children) => Directionality(
        textDirection: TextDirection.ltr,
        child: GridView.count(crossAxisCount: columns, children: children),
      );
      await tester.pumpWidget(grid(4, children));
      await tester.pumpWidget(
        grid(
          2,
          List<Widget>.of(children)
            ..[18] = _LifecycleTile(events)
            ..[19] = LayoutBuilder(
              builder: (context, constraints) {
                events.add('layout');
                return const Text('tile 19');
              },
            ),
        ),
      );
      expect(events, ['init', 'build', 'dispose']);
      expect(find.text('tile 18', skipOffstage: false), findsNothing);
      expect(find.text('tile 19', skipOffstage: false), findsNothing);
    },
  );

  testWidgets(
    'A changed cached child retains its global key through grid reflow',
    (tester) async {
      final key = GlobalKey();
      Widget grid(int columns) => Directionality(
        textDirection: TextDirection.ltr,
        child: GridView.count(
          crossAxisCount: columns,
          children: List.generate(
            40,
            (index) => index == 5
                ? Builder(key: key, builder: (_) => const Text('tile 5'))
                : Text('tile $index'),
          ),
        ),
      );
      await tester.pumpWidget(grid(4));
      final before = key.currentContext;
      expect(before, isNotNull);
      await tester.pumpWidget(grid(2));
      expect(key.currentContext, same(before));
      expect(
        tester.getTopLeft(find.byKey(key, skipOffstage: false)),
        const Offset(400, 800),
      );
    },
  );
}
