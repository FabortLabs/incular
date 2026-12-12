import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (platform, afterDisposal) in [
    (TargetPlatform.iOS, false),
    (TargetPlatform.android, false),
    (TargetPlatform.android, true),
  ]) {
    testWidgets(
      'focus delivery when a third route covers the target ${afterDisposal ? 'after' : 'before'} disposal',
      (WidgetTester tester) async {
        final messenger = tester.binding.defaultBinaryMessenger;
        final requests = <int?>[];
        messenger.setMockDecodedMessageHandler<Object?>(
          SystemChannels.accessibility,
          (message) async {
            if (message is Map<Object?, Object?> &&
                message['type'] == 'focus') {
              requests.add(message['nodeId'] as int?);
            }
            return null;
          },
        );
        final focus = ServicesBinding.instance.accessibilityFocus;
        final previous = focus.value;
        final navigator = GlobalKey<NavigatorState>();
        Route<void> route(String name, {Duration exit = Duration.zero}) =>
            PageRouteBuilder<void>(
              settings: RouteSettings(name: name),
              transitionDuration: Duration.zero,
              reverseTransitionDuration: exit,
              pageBuilder: (_, _, _) => Center(child: Text(name)),
            );

        try {
          await tester.pumpWidget(
            WidgetsApp(
              color: const Color(0xFF000000),
              navigatorKey: navigator,
              onGenerateRoute: (settings) => route(settings.name!),
            ),
          );
          await tester.pumpAndSettle();
          focus.value = 5;
          navigator.currentState!.push(
            route('/dialog', exit: const Duration(milliseconds: 150)),
          );
          await tester.pumpAndSettle();
          focus.value = 9;

          navigator.currentState!.pop();
          await tester.pump();
          if (afterDisposal) {
            await tester.pumpAndSettle();
            expect(requests, isEmpty);
          }
          navigator.currentState!.push(route('/new'));
          await tester.pump();
          focus.value = 17;
          await tester.pumpAndSettle();
          await tester.pump(const Duration(milliseconds: 300));
          expect(find.text('/new'), findsOneWidget);
          expect(requests, [5]);
        } finally {
          focus.value = previous;
          messenger.setMockDecodedMessageHandler<Object?>(
            SystemChannels.accessibility,
            null,
          );
        }
      },
      variant: TargetPlatformVariant.only(platform),
    );
  }
}
