// Authored: changing the PageView's controller should not replace its position.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class StillPage extends Page<void> {
  const StillPage({required this.child, super.key});
  final Widget child;

  @override
  Route<void> createRoute(BuildContext context) => PageRouteBuilder<void>(
    settings: this,
    transitionDuration: Duration.zero,
    reverseTransitionDuration: Duration.zero,
    pageBuilder: (_, _, _) => child,
  );
}

void main() {
  for (final (warm, overrideTarget) in [(false, false), (false, true), (true, false)]) {
    testWidgets('a covered PageView hands its live position to B (warm: $warm, override: $overrideTarget)', (
      tester,
    ) async {
      final events = <String>[];
      final first = PageController(
        onAttach: (_) => events.add('attach A'),
        onDetach: (_) => events.add('detach A'),
      );
      final second = PageController(
        initialPage: 2,
        onAttach: (_) => events.add('attach B'),
        onDetach: (_) => events.add('detach B'),
      );
      final useSecond = ValueNotifier(false);
      addTearDown(first.dispose);
      addTearDown(second.dispose);
      addTearDown(useSecond.dispose);
      final lower = StillPage(
        key: const ValueKey('pages'),
        child: ValueListenableBuilder<bool>(
          valueListenable: useSecond,
          builder: (_, which, _) => PageView(
            controller: which ? second : first,
            children: const [Text('Zero'), Text('One'), Text('Two')],
          ),
        ),
      );
      const upper = StillPage(key: ValueKey('cover'), child: SizedBox.shrink());
      Widget tree(bool covered) => Directionality(
        textDirection: TextDirection.ltr,
        child: Navigator(onDidRemovePage: (_) {}, pages: [lower, if (covered) upper]),
      );

      await tester.pumpWidget(tree(!warm));
      await tester.pumpAndSettle();
      final position = first.position;
      expect(events, ['attach A']);
      expect(position.hasViewportDimension, warm);
      first.jumpToPage(1);
      if (warm) {
        await tester.pumpAndSettle();
        expect(first.page, 1.0);
        await tester.pumpWidget(tree(true));
        await tester.pumpAndSettle();
      }
      expect(find.text('One'), findsNothing);
      useSecond.value = true;
      await tester.pump();
      expect(events, ['attach A', 'detach A', 'attach B']);
      expect(first.hasClients, isFalse);
      expect(second.hasClients, isTrue);
      expect(second.position, same(position));
      expect(second.position.hasViewportDimension, warm);
      expect(second.page, warm ? 1.0 : null);
      if (overrideTarget) {
        second.jumpToPage(2);
      }
      expect(() => first.jumpToPage(0), throwsAssertionError);

      await tester.pumpWidget(tree(false));
      await tester.pumpAndSettle();
      expect(second.page, overrideTarget ? 2.0 : 1.0);
      expect(find.text(overrideTarget ? 'Two' : 'One'), findsOneWidget);
    });
  }
}
