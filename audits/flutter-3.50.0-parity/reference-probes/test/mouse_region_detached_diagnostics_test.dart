import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'retiring a MouseRegion makes its render object invalid without a late exit',
    (WidgetTester tester) async {
      final List<String> events = <String>[];
      Widget view(bool mounted) => Center(
        child: mounted
            ? MouseRegion(
                cursor: SystemMouseCursors.click,
                onEnter: (_) => events.add('enter'),
                onExit: (_) => events.add('exit'),
                child: const SizedBox.square(dimension: 100),
              )
            : const SizedBox.shrink(),
      );

      await tester.pumpWidget(view(true));
      final TestGesture mouse = await tester.createGesture(
        kind: PointerDeviceKind.mouse,
      );
      await mouse.addPointer(location: const Offset(400, 300));
      addTearDown(mouse.removePointer);
      await tester.pump();
      expect(events, <String>['enter']);
      events.clear();
      final RenderMouseRegion retired = tester.renderObject(
        find.byType(MouseRegion),
      );
      expect(retired.validForMouseTracker, isTrue);

      await tester.pumpWidget(view(false));
      expect(retired.validForMouseTracker, isFalse);
      final DiagnosticPropertiesBuilder diagnostics =
          DiagnosticPropertiesBuilder();
      retired.debugFillProperties(diagnostics);
      expect(
        diagnostics.properties.map(
          (DiagnosticsNode property) => property.toString(),
        ),
        contains('invalid for MouseTracker'),
      );
      await mouse.moveTo(const Offset(401, 301));
      expect(events, isEmpty);

      await tester.pumpWidget(view(true));
      final RenderMouseRegion current = tester.renderObject(
        find.byType(MouseRegion),
      );
      expect(identical(current, retired), isFalse);
      expect(current.validForMouseTracker, isTrue);
      expect(events, <String>['enter']);
    },
  );
}
