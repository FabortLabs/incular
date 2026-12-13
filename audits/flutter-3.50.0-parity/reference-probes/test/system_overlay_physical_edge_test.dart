// Authored: verify Android's navigation sample in physical, not logical, pixels.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const blue = Color(0xFF2196F3);

void main() {
  testWidgets(
    'navigation overlay probes one physical pixel from the padding midpoint',
    (tester) async {
      addTearDown(tester.view.reset);
      Future<void> check(double height, Color? expected) async {
        await tester.pumpWidget(const SizedBox.expand());
        SystemChrome.setSystemUIOverlayStyle(const SystemUiOverlayStyle());
        await tester.idle();
        await tester.pumpWidget(
          Align(
            alignment: Alignment.bottomCenter,
            child: AnnotatedRegion<SystemUiOverlayStyle>(
              value: const SystemUiOverlayStyle(systemNavigationBarColor: blue),
              child: SizedBox(width: 100, height: height),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(
          SystemChrome.latestStyle?.systemNavigationBarColor,
          expected,
          reason: 'DPR ${tester.view.devicePixelRatio}, height $height',
        );
      }

      for (final dpr in [1.0, 2.0, 4.0]) {
        tester.view
          ..devicePixelRatio = dpr
          ..physicalSize = Size(480 * dpr, 960 * dpr)
          ..viewPadding = FakeViewPadding(top: 25 * dpr, bottom: 54 * dpr)
          ..padding = FakeViewPadding(top: 25 * dpr, bottom: 54 * dpr);
        final height = 27 + 1 / dpr;
        await check(height - 0.125, null);
        await check(height, blue);
        await check(height + 0.125, blue);
      }

      tester.view
        ..devicePixelRatio = 2
        ..physicalSize = const Size(960, 1920)
        ..viewInsets = const FakeViewPadding(bottom: 400)
        ..viewPadding = const FakeViewPadding(top: 50, bottom: 108)
        ..padding = const FakeViewPadding(top: 50);
      await check(2, blue);
    },
    variant: const TargetPlatformVariant(<TargetPlatform>{
      TargetPlatform.android,
    }),
  );
}
