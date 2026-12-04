import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('disabled hidden tab keeps its inner route until reselected', (
    tester,
  ) async {
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    final host = <bool>[];
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'SystemNavigator.setFrameworkHandlesBack') {
        host.add(call.arguments as bool);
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

    final tab = ValueNotifier(0);
    final nested = GlobalKey<NavigatorState>();
    var popCalls = 0;
    addTearDown(tab.dispose);
    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xff000000),
        pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
          settings: settings,
          pageBuilder: (context, _, _) => builder(context),
        ),
        home: ValueListenableBuilder<int>(
          valueListenable: tab,
          builder: (_, index, navigator) => IndexedStack(
            index: index < 2 ? index : null,
            children: [
              NavigatorPopHandler<Object?>(
                enabled: index == 0,
                onPopWithResult: (result) {
                  popCalls++;
                  nested.currentState!.pop(result);
                },
                child: navigator!,
              ),
              const Center(child: Text('other tab')),
            ],
          ),
          child: Navigator(
            key: nested,
            onGenerateRoute: (settings) => PageRouteBuilder<void>(
              settings: settings,
              pageBuilder: (_, _, _) => const Text('nested root'),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final original = nested.currentState!;
    original.push<void>(
      PageRouteBuilder<void>(
        pageBuilder: (_, _, _) => const Text('nested detail'),
      ),
    );
    await tester.pumpAndSettle();
    expect(host.last, isTrue);
    expect(find.text('nested detail'), findsOneWidget);

    for (final hidden in [1, 2]) {
      tab.value = hidden;
      await tester.pumpAndSettle();
      expect(host.last, isFalse);
      expect(await tester.binding.handlePopRoute(), isFalse);
      expect(popCalls, 0);
      expect(original.canPop(), isTrue);
      expect(
        find.text('other tab'),
        hidden == 1 ? findsOneWidget : findsNothing,
      );
    }

    tab.value = 0;
    await tester.pumpAndSettle();
    expect(host.last, isTrue);
    expect(nested.currentState, same(original));
    expect(find.text('nested detail'), findsOneWidget);
    expect(await tester.binding.handlePopRoute(), isTrue);
    await tester.pumpAndSettle();
    expect(popCalls, 1);
    expect(original.canPop(), isFalse);
    expect(find.text('nested root'), findsOneWidget);
    expect(host.last, isFalse);
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));
}
