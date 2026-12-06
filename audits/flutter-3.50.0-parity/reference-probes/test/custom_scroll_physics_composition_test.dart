import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Rule extends ScrollPhysics {
  const _Rule(this.name, this.log, {this.answer, super.parent});

  final String name;
  final List<String> log;
  final bool? answer;

  @override
  _Rule applyTo(ScrollPhysics? ancestor) {
    return _Rule(name, log, answer: answer, parent: buildParent(ancestor));
  }

  @override
  bool recommendDeferredLoading(
    double velocity,
    ScrollMetrics metrics,
    BuildContext context,
  ) {
    final double side = View.of(context).physicalSize.longestSide;
    log.add(
      '$name ${metrics.pixels} ${metrics.viewportDimension} ${metrics.devicePixelRatio} $side $velocity',
    );
    return answer ?? super.recommendDeferredLoading(velocity, metrics, context);
  }
}

void main() {
  testWidgets(
    'custom scroll policies retain the nearest override and the root threshold',
    (WidgetTester tester) async {
      tester.view.physicalSize = const Size(900, 600);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.reset);
      final controller = ScrollController(initialScrollOffset: 40);
      addTearDown(controller.dispose);

      late BuildContext queryContext;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox(
              width: 120,
              height: 100,
              child: Builder(
                builder: (context) {
                  queryContext = context;
                  return ListView.builder(
                    controller: controller,
                    itemCount: 3,
                    itemExtent: 100,
                    itemBuilder: (_, index) => Text('Item $index'),
                  );
                },
              ),
            ),
          ),
        ),
      );
      final ScrollPosition metrics = controller.position;
      expect(metrics.maxScrollExtent, 200);

      final log = <String>[];
      final a = _Rule('a', log);
      final b = _Rule('b', log, answer: true);
      final c = _Rule('c', log);
      final d = _Rule('d', log, answer: false);
      final e = _Rule('e', log, answer: true);
      final ab = a.applyTo(b);
      final abc = ab.applyTo(c);
      final de = d.applyTo(e);
      final abcde = abc.applyTo(de);

      void check(
        _Rule physics,
        double velocity,
        bool result,
        List<String> path,
      ) {
        log.clear();
        expect(
          physics.recommendDeferredLoading(velocity, metrics, queryContext),
          result,
        );
        expect(log, [
          for (final String name in path)
            '$name 40.0 100.0 2.0 900.0 $velocity',
        ]);
      }

      check(ab, 75, true, ['a', 'b']);
      check(abcde, 75, true, ['a', 'b']);
      check(a.applyTo(c).applyTo(de), 1100, false, ['a', 'c', 'd']);
      check(_Rule('a', log, answer: false).applyTo(abcde), 1100, false, ['a']);
      check(a.applyTo(c), 900, false, ['a', 'c']);
      check(a.applyTo(c), -901, true, ['a', 'c']);
    },
  );
}
