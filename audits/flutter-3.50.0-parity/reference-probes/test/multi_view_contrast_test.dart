import 'dart:ui' as ui;

import 'package:flutter/src/widgets/_accessibility_evaluations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _AuxiliaryView extends TestFlutterView {
  _AuxiliaryView(TestFlutterView base)
    : super(
        view: base,
        platformDispatcher: base.platformDispatcher as TestPlatformDispatcher,
        display: base.display as TestDisplay,
      );

  @override
  int get viewId => 424;

  // A test-engine surface is not allowed to render a second engine scene.
  // The framework can still record and rasterize this view's retained layers.
  @override
  void render(ui.Scene scene, {ui.Size? size}) {}

  @override
  void updateSemantics(ui.SemanticsUpdate update) {}
}

void main() {
  testWidgets('Contrast evaluation across two views with the same label', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1.25;
    tester.view.physicalSize = const ui.Size(300, 150);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final auxiliary = _AuxiliaryView(tester.view)
      ..devicePixelRatio = 2
      ..physicalSize = const ui.Size(480, 240);
    final semantics = tester.ensureSemantics();
    const rule = MinimumTextContrastEvaluation(
      minNormalTextContrastRatio: 4.5,
      minLargeTextContrastRatio: 3,
    );
    Widget scene(ui.Color color, String text) => Directionality(
      textDirection: ui.TextDirection.ltr,
      child: ColoredBox(
        color: const ui.Color(0xFFFFFFFF),
        child: Center(
          child: Text(text, style: TextStyle(color: color, fontSize: 14)),
        ),
      ),
    );
    try {
      for (final sameLabel in [true, false]) {
        for (final lowInPrimary in [true, false]) {
          const weak = ui.Color(0xFFEEEEEE);
          const strong = ui.Color(0xFF000000);
          await tester.pumpWidget(
            ViewCollection(
              views: [
                View(
                  view: tester.view,
                  child: scene(
                    lowInPrimary ? weak : strong,
                    'same label in both views',
                  ),
                ),
                View(
                  view: auxiliary,
                  child: scene(
                    lowInPrimary ? strong : weak,
                    sameLabel
                        ? 'same label in both views'
                        : 'next label in both views',
                  ),
                ),
              ],
            ),
            wrapWithView: false,
          );
          final result = await tester.runAsync(
            () => rule.evaluate(tester.binding),
          );
          final violations = result!.violations;
          expect(
            violations,
            hasLength(sameLabel && !lowInPrimary ? 2 : 1),
            reason:
                'same label: $sameLabel, low contrast in primary: $lowInPrimary',
          );
          expect(
            violations.every(
              (entry) => identical(entry.node, violations.first.node),
            ),
            isTrue,
          );
        }
      }
    } finally {
      semantics.dispose();
    }
  });
}
