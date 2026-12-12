import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a final scroll tick happens before the same-frame detach', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final offsets = <double>[];
    controller.addListener(() {
      expect(controller.hasClients, isTrue);
      offsets.add(controller.offset);
    });
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListView(
          controller: controller,
          children: const [SizedBox(height: 200000)],
        ),
      ),
    );
    var completions = 0;
    final result = controller
        .animateTo(
          1000,
          duration: const Duration(seconds: 1),
          curve: Curves.linear,
        )
        .then((_) => completions++);
    await tester.pump();
    expect(offsets, isEmpty);
    expect(completions, 0);
    await tester.pumpWidget(
      const SizedBox.shrink(),
      duration: const Duration(seconds: 2),
    );
    await result;
    expect(controller.hasClients, isFalse);
    expect(offsets, [1000]);
    expect(completions, 1);
    await tester.pump(const Duration(seconds: 1));
    expect(offsets, [1000]);
    expect(completions, 1);
  });
}
