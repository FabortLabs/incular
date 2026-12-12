import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Driven lazy list walks the intervening cache rows', (
    WidgetTester tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final trace = <(int, bool)>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListView.builder(
          controller: controller,
          itemBuilder: (BuildContext context, int index) {
            trace.add((
              index,
              Scrollable.recommendDeferredLoadingForContext(context),
            ));
            return const SizedBox(height: 50);
          },
        ),
      ),
    );
    await tester.pumpAndSettle();
    controller.animateTo(
      5000,
      duration: const Duration(seconds: 2),
      curve: Curves.linear,
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(controller.offset, 1250);
    expect(trace, <(int, bool)>[
      for (var index = 0; index < 17; index++) (index, false),
      for (var index = 17; index < 42; index++) (index, true),
    ]);

    await tester.pumpAndSettle();
    expect(controller.offset, 5000);
    expect(trace, <(int, bool)>[
      for (var index = 0; index < 17; index++) (index, false),
      for (var index = 17; index < 112; index++) (index, true),
      for (var index = 112; index < 117; index++) (index, false),
    ]);
  });
}
