import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  // The pinned source loop breaks before pumping because its != clauses
  // are joined by OR. Give each publicly settable policy a real fixture.
  for (final childPolicy in <ContentSensitivity>[
    ContentSensitivity.sensitive,
    ContentSensitivity.autoSensitive,
    ContentSensitivity.notSensitive,
  ]) {
    testWidgets('outer Sensitive gates nested ${childPolicy.name}', (
      WidgetTester tester,
    ) async {
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      final initialAck = Completer<void>();
      final writes = <int>[];
      messenger.setMockMethodCallHandler(SystemChannels.sensitiveContent, (
        MethodCall call,
      ) async {
        switch (call.method) {
          case 'SensitiveContent.isSupported':
            return true;
          case 'SensitiveContent.getContentSensitivity':
            return ContentSensitivity.autoSensitive.index;
          case 'SensitiveContent.setContentSensitivity':
            writes.add(call.arguments as int);
            if (writes.length == 1) {
              await initialAck.future;
            }
            return null;
          default:
            fail('Unexpected sensitivity request: ${call.method}');
        }
      });
      addTearDown(() {
        messenger.setMockMethodCallHandler(
          SystemChannels.sensitiveContent,
          null,
        );
      });

      const content = Text('protected', textDirection: TextDirection.ltr);
      await tester.pumpWidget(
        SensitiveContent(
          sensitivity: ContentSensitivity.sensitive,
          child: SensitiveContent(sensitivity: childPolicy, child: content),
        ),
      );
      await tester.pump();
      expect(writes, <int>[ContentSensitivity.sensitive.index]);
      expect(find.text('protected'), findsNothing);

      initialAck.complete();
      await tester.pumpAndSettle();
      expect(find.text('protected'), findsOneWidget);
      expect(
        SensitiveContentHost.instance.calculatedContentSensitivity,
        ContentSensitivity.sensitive,
      );
      expect(writes, <int>[ContentSensitivity.sensitive.index]);

      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
      expect(
        SensitiveContentHost.instance.calculatedContentSensitivity,
        isNull,
      );
      expect(writes, <int>[
        ContentSensitivity.sensitive.index,
        ContentSensitivity.autoSensitive.index,
      ]);
    });
  }
}
