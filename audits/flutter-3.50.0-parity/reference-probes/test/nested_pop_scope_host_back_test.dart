import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'an outer veto around a nested root keeps Android Back ownership',
    (tester) async {
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      final ownership = <bool>[];
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'SystemNavigator.setFrameworkHandlesBack') {
          ownership.add(call.arguments as bool);
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      await messenger.handlePlatformMessage(
        'flutter/lifecycle',
        const StringCodec().encodeMessage(AppLifecycleState.resumed.toString()),
        (_) {},
      );

      final key = GlobalKey<NavigatorState>();
      final allowed = ValueNotifier(false);
      addTearDown(allowed.dispose);
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xff000000),
          pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
            settings: settings,
            pageBuilder: (context, _, _) => builder(context),
          ),
          home: ValueListenableBuilder<bool>(
            valueListenable: allowed,
            builder: (context, mayPop, child) =>
                PopScope(canPop: mayPop, child: child!),
            child: Navigator(
              key: key,
              onGenerateRoute: (settings) => PageRouteBuilder<void>(
                settings: settings,
                pageBuilder: (_, _, _) => const Text('Nested Page'),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final nested = key.currentState;
      expect(nested, isNotNull);
      expect(ownership.last, isTrue);
      expect(await tester.binding.handlePopRoute(), isTrue);
      expect(find.text('Nested Page'), findsOneWidget);

      allowed.value = true;
      await tester.pumpAndSettle();
      expect(ownership.last, isFalse);
      expect(await tester.binding.handlePopRoute(), isFalse);
      expect(key.currentState, same(nested));
      expect(find.text('Nested Page'), findsOneWidget);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );
}
