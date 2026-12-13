// Authored probe clarifying why the covered PageView has no dimensions.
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
  for (final animated in [false, true]) {
    testWidgets('an initially covered page accepts a command before layout (animated: $animated)', (
      tester,
    ) async {
      final controller = PageController();
      addTearDown(controller.dispose);
      final bottom = StillPage(
        key: const ValueKey('pages'),
        child: PageView(
          controller: controller,
          children: const [Text('One'), Text('Two')],
        ),
      );
      const upper = StillPage(key: ValueKey('cover'), child: SizedBox.shrink());
      Widget tree(bool cover) => Directionality(
        textDirection: TextDirection.ltr,
        child: Navigator(
          onDidRemovePage: (_) {},
          pages: [bottom, if (cover) upper],
        ),
      );

      await tester.pumpWidget(tree(true));
      expect(controller.hasClients, isTrue);
      expect(controller.position.hasViewportDimension, isFalse);
      expect(controller.page, isNull);
      expect(find.text('One'), findsNothing);
      if (animated) {
        controller.animateToPage(
          1,
          duration: const Duration(milliseconds: 50),
          curve: Curves.bounceIn,
        );
      } else {
        controller.jumpToPage(1);
      }
      expect(tester.takeException(), isNull);

      await tester.pumpWidget(tree(false));
      await tester.pumpAndSettle();
      expect(controller.page, 1.0);
      expect(find.text('Two'), findsOneWidget);
    });
  }
}
