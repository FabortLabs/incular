import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a hidden retained guard owns Back until it actually unmounts', (
    tester,
  ) async {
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

    final mode = ValueNotifier(0);
    final probe = GlobalKey();
    final child = GlobalKey();
    final attempts = <bool>[];
    addTearDown(mode.dispose);
    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xff000000),
        pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
          settings: settings,
          pageBuilder: (context, _, _) => builder(context),
        ),
        home: Builder(
          key: probe,
          builder: (_) => ValueListenableBuilder<int>(
            valueListenable: mode,
            builder: (_, value, guard) => Visibility(
              visible: value == 0,
              maintainState: value != 2,
              child: guard!,
            ),
            child: PopScope<Object?>(
              canPop: false,
              onPopInvokedWithResult: (popped, _) => attempts.add(popped),
              child: SizedBox(key: child, width: 30, height: 30),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final route = ModalRoute.of(probe.currentContext!)!;
    final original = child.currentContext;

    for (var state = 0; state < 3; state++) {
      mode.value = state;
      await tester.pumpAndSettle();
      final mounted = state != 2;
      expect(ModalRoute.of(probe.currentContext!), same(route));
      expect(child.currentContext, mounted ? same(original) : isNull);
      expect(
        route.popDisposition,
        mounted ? RoutePopDisposition.doNotPop : RoutePopDisposition.bubble,
      );
      expect(ownership.last, mounted);
      expect(await tester.binding.handlePopRoute(), mounted);
    }
    expect(attempts, [false, false]);
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));
}
