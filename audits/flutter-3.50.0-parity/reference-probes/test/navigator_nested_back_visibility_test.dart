import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final opaque in <bool>[true, false]) {
    testWidgets(
      'system back ignores a noncurrent nested navigator, opaque=$opaque',
      (WidgetTester tester) async {
        final outer = GlobalKey<NavigatorState>();
        final inner = GlobalKey<NavigatorState>();
        PageRouteBuilder<void> page(Widget body, {bool opaque = true}) =>
            PageRouteBuilder<void>(
              opaque: opaque,
              transitionDuration: Duration.zero,
              reverseTransitionDuration: Duration.zero,
              pageBuilder: (_, _, _) => body,
            );
        await tester.pumpWidget(
          WidgetsApp(
            color: const Color(0xFF000000),
            navigatorKey: outer,
            pageRouteBuilder:
                <T>(RouteSettings settings, WidgetBuilder builder) =>
                    PageRouteBuilder<T>(
                      settings: settings,
                      pageBuilder: (_, _, _) => Builder(builder: builder),
                    ),
            home: const Text('outer base'),
          ),
        );
        outer.currentState!.push(
          page(
            NavigatorPopHandler<Object?>(
              onPopWithResult: (_) => inner.currentState!.pop(),
              child: Navigator(
                key: inner,
                onGenerateRoute: (_) => page(const Text('inner home')),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        inner.currentState!.push(page(const Text('inner detail')));
        await tester.pumpAndSettle();
        final Element detail = tester.element(find.text('inner detail'));

        outer.currentState!.push(
          page(const Text('outer cover'), opaque: opaque),
        );
        await tester.pumpAndSettle();
        expect(find.text('outer cover'), findsOneWidget);
        expect(await tester.binding.handlePopRoute(), isTrue);
        await tester.pumpAndSettle();
        expect(find.text('outer cover'), findsNothing);
        expect(
          identical(tester.element(find.text('inner detail')), detail),
          isTrue,
        );

        expect(await tester.binding.handlePopRoute(), isTrue);
        await tester.pumpAndSettle();
        expect(find.text('inner home'), findsOneWidget);
        expect(find.text('inner detail'), findsNothing);

        expect(await tester.binding.handlePopRoute(), isTrue);
        await tester.pumpAndSettle();
        expect(find.text('outer base'), findsOneWidget);
        expect(inner.currentState, isNull);
      },
    );
  }
}
