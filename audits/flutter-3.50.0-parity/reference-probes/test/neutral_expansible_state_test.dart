import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('closed retained body keeps its element but mutes TickerMode', (
    tester,
  ) async {
    final controller = ExpansibleController();
    addTearDown(controller.dispose);
    const childKey = ValueKey<String>('body state');
    bool? tickerEnabled;
    await tester.pumpWidget(
      TestWidgetsApp(
        home: Expansible(
          controller: controller,
          animationStyle: AnimationStyle.noAnimation,
          headerBuilder: (context, animation) => const SizedBox(height: 14),
          bodyBuilder: (context, animation) => Builder(
            builder: (context) {
              tickerEnabled = TickerMode.of(context);
              return const SizedBox(key: childKey, height: 50);
            },
          ),
        ),
      ),
    );
    final anyBody = find.byKey(childKey, skipOffstage: false);
    final element = tester.element(anyBody);
    expect(find.byKey(childKey), findsNothing);
    expect(tickerEnabled, false);
    controller.expand();
    await tester.pump();
    expect(find.byKey(childKey), findsOneWidget);
    expect(identical(tester.element(anyBody), element), true);
    expect(tickerEnabled, true);
    controller.collapse();
    await tester.pump();
    expect(find.byKey(childKey), findsNothing);
    expect(identical(tester.element(anyBody), element), true);
    expect(tickerEnabled, false);
  });

  testWidgets(
    'keyed page storage restores the controller before its first frame',
    (tester) async {
      final storage = PageStorageBucket();
      final first = ExpansibleController();
      final next = ExpansibleController();
      addTearDown(first.dispose);
      addTearDown(next.dispose);
      Widget panel(ExpansibleController controller) => TestWidgetsApp(
        home: PageStorage(
          bucket: storage,
          child: Expansible(
            key: const PageStorageKey<String>('expansible settings'),
            controller: controller,
            animationStyle: AnimationStyle.noAnimation,
            headerBuilder: (_, _) => const Text('Header'),
            bodyBuilder: (_, _) => const Text('Body'),
          ),
        ),
      );
      await tester.pumpWidget(panel(first));
      expect(find.text('Body'), findsNothing);
      first.toggle();
      await tester.pump();
      expect(find.text('Body'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
      expect(next.isExpanded, false);
      await tester.pumpWidget(panel(next));
      expect(next.isExpanded, true);
      expect(find.text('Body'), findsOneWidget);
    },
  );
}
