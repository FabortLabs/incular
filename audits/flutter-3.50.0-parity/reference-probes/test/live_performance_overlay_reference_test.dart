import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('the performance override changes a mounted WidgetsApp on reassemble', (tester) async {
    final old = WidgetsApp.showPerformanceOverlayOverride;
    addTearDown(() => WidgetsApp.showPerformanceOverlayOverride = old);
    WidgetsApp.showPerformanceOverlayOverride = false;
    const body = ValueKey('visible content');
    await tester.pumpWidget(WidgetsApp(
      color: const Color(0xff000000),
      debugShowCheckedModeBanner: false,
      builder: (_, _) => const SizedBox(key: body, width: 60, height: 40),
    ));
    expect(find.byKey(body), findsOneWidget);
    expect(find.byType(PerformanceOverlay), findsNothing);

    for (final enabled in [true, false]) {
      WidgetsApp.showPerformanceOverlayOverride = enabled;
      // This is the same rebuild used by the native VM service extension.
      tester.binding.buildOwner!.reassemble(tester.binding.rootElement!);
      await tester.pump();
      expect(find.byKey(body), findsOneWidget);
      expect(find.byType(PerformanceOverlay), enabled ? findsOneWidget : findsNothing);
    }
  });

  testWidgets('the banner override changes a mounted WidgetsApp on reassemble', (tester) async {
    final old = WidgetsApp.debugAllowBannerOverride;
    addTearDown(() => WidgetsApp.debugAllowBannerOverride = old);
    WidgetsApp.debugAllowBannerOverride = true;
    const body = ValueKey('visible content');
    await tester.pumpWidget(WidgetsApp(
      color: const Color(0xff000000),
      builder: (_, _) => const SizedBox(key: body, width: 60, height: 40),
    ));
    expect(find.byType(CheckedModeBanner), findsOneWidget);

    for (final enabled in [false, true]) {
      WidgetsApp.debugAllowBannerOverride = enabled;
      tester.binding.buildOwner!.reassemble(tester.binding.rootElement!);
      await tester.pump();
      expect(find.byKey(body), findsOneWidget);
      expect(find.byType(CheckedModeBanner), enabled ? findsOneWidget : findsNothing);
    }
  });
}
