import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Pages extends SliverChildBuilderDelegate {
  _Pages(int count, this.log)
    : super((BuildContext context, int i) {
        log.add('page:$i');
        return const SizedBox(height: 300);
      }, childCount: count);

  final List<String> log;

  @override
  void didFinishLayout(int firstIndex, int lastIndex) {
    log.add('layout:$firstIndex-$lastIndex');
  }
}

Widget _view(PageController controller, int count, List<String> log) =>
    Directionality(
      textDirection: TextDirection.ltr,
      child: PageView.custom(
        scrollDirection: Axis.vertical,
        controller: controller,
        padEnds: false,
        childrenDelegate: _Pages(count, log),
      ),
    );

void main() {
  testWidgets('Custom page delegates report the retained range after layout', (
    WidgetTester tester,
  ) async {
    final controller = PageController(viewportFraction: 0.25);
    addTearDown(controller.dispose);
    final log = <String>[];
    final pager = _view(controller, 8, log);
    expect(log, isEmpty);
    await tester.pumpWidget(pager);
    expect(log, ['page:0', 'page:1', 'page:2', 'page:3', 'layout:0-3']);

    log.clear();
    controller.jumpTo(300);
    await tester.pumpAndSettle();
    expect(log, ['page:4', 'page:5', 'layout:2-5']);
    expect(controller.offset, 300);
  });

  testWidgets('An empty custom pager still reports completion', (
    WidgetTester tester,
  ) async {
    final controller = PageController(viewportFraction: 0.25);
    addTearDown(controller.dispose);
    final log = <String>[];
    await tester.pumpWidget(_view(controller, 0, log));
    expect(log, ['layout:0-0']);
    expect(controller.offset, 0);
  });

  testWidgets(
    'Custom pager reports cached pages as part of the retained range',
    (WidgetTester tester) async {
      final controller = PageController(viewportFraction: 0.25);
      addTearDown(controller.dispose);
      final log = <String>[];
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: PageView.custom(
            scrollDirection: Axis.vertical,
            controller: controller,
            padEnds: false,
            allowImplicitScrolling: true,
            childrenDelegate: _Pages(8, log),
          ),
        ),
      );
      expect(log, [
        ...List<String>.generate(8, (int i) => 'page:$i'),
        'layout:0-7',
      ]);
      log.clear();
      controller.jumpTo(300);
      await tester.pumpAndSettle();
      expect(log, ['layout:0-7']);
    },
  );
}
