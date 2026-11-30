import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'uncontrolled blocks the cursor underneath without a native update',
    (WidgetTester tester) async {
      final messenger = tester.binding.defaultBinaryMessenger;
      final cursors = <String>[];
      messenger.setMockMethodCallHandler(SystemChannels.mouseCursor, (
        call,
      ) async {
        if (call.method == 'activateSystemCursor') {
          cursors.add(
            (call.arguments as Map<Object?, Object?>)['kind']! as String,
          );
        }
      });
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      try {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Stack(
              children: const <Widget>[
                Positioned(
                  left: 0,
                  top: 0,
                  child: MouseRegion(
                    cursor: SystemMouseCursors.text,
                    child: SizedBox.square(dimension: 20),
                  ),
                ),
                Positioned(
                  left: 30,
                  top: 0,
                  child: MouseRegion(
                    cursor: SystemMouseCursors.click,
                    child: SizedBox.square(dimension: 20),
                  ),
                ),
                Positioned(
                  left: 30,
                  top: 0,
                  child: MouseRegion(
                    opaque: false,
                    cursor: MouseCursor.uncontrolled,
                    child: SizedBox.square(dimension: 20),
                  ),
                ),
                Positioned(
                  left: 60,
                  top: 0,
                  child: MouseRegion(
                    cursor: SystemMouseCursors.text,
                    child: SizedBox.square(dimension: 20),
                  ),
                ),
              ],
            ),
          ),
        );
        await mouse.addPointer(location: const Offset(5, 5));
        await tester.pump();
        expect(cursors, <String>['text']);
        await mouse.moveTo(const Offset(35, 5));
        await tester.pump();
        expect(cursors, <String>['text']);
        await mouse.moveTo(const Offset(65, 5));
        await tester.pump();
        expect(cursors, <String>['text', 'text']);
      } finally {
        await mouse.removePointer();
        messenger.setMockMethodCallHandler(SystemChannels.mouseCursor, null);
      }
    },
  );
}
