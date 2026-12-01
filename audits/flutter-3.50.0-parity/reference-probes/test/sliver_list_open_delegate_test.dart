import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('An uncounted SliverList delegate is lazy and resolves its end', (
    WidgetTester tester,
  ) async {
    final calls = <int>[];
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final child = SliverList(
      delegate: SliverChildBuilderDelegate((BuildContext context, int index) {
        calls.add(index);
        return index < 12 ? const SizedBox(height: 100) : null;
      }),
    );
    final scroll = CustomScrollView(
      controller: controller,
      slivers: <Widget>[child],
    );
    expect(calls, isEmpty);
    await tester.pumpWidget(
      Directionality(textDirection: TextDirection.ltr, child: scroll),
    );
    expect(calls, List<int>.generate(9, (int index) => index));
    expect(controller.position.maxScrollExtent, double.infinity);

    controller.jumpTo(600);
    await tester.pumpAndSettle();
    expect(calls, List<int>.generate(13, (int index) => index));
    expect(controller.position.maxScrollExtent, 600);
  });

  testWidgets('A counted SliverList delegate can still end on a null child', (
    WidgetTester tester,
  ) async {
    final calls = <int>[];
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final child = SliverList(
      delegate: SliverChildBuilderDelegate((BuildContext context, int index) {
        calls.add(index);
        return index < 4 ? const SizedBox(height: 100) : null;
      }, childCount: 42),
    );
    expect(calls, isEmpty);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          controller: controller,
          slivers: <Widget>[child],
        ),
      ),
    );
    expect(calls, <int>[0, 1, 2, 3, 4]);
    expect(controller.position.maxScrollExtent, 0);
  });
}
