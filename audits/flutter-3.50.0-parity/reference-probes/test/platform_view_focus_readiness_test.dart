// Authored: delay AndroidView creation and send a view-focus notification.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('platform focus commands wait for view creation', (tester) async {
    final creation = Completer<int>();
    final inputClients = <int>[];
    final cleared = <int>[];
    late int id;
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
      call,
    ) async {
      if (call.method == 'create') {
        id = (call.arguments as Map<Object?, Object?>)['id']! as int;
        return creation.future;
      }
      if (call.method == 'clearFocus') {
        cleared.add(call.arguments as int);
      }
      return null;
    });
    messenger.setMockMethodCallHandler(SystemChannels.textInput, (call) async {
      if (call.method == 'TextInput.setPlatformViewClient') {
        inputClients.add(
          (call.arguments as Map<Object?, Object?>)['platformViewId']! as int,
        );
      }
      return null;
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(SystemChannels.platform_views, null);
      messenger.setMockMethodCallHandler(SystemChannels.textInput, null);
    });

    final sibling = FocusNode();
    addTearDown(sibling.dispose);
    await tester.pumpWidget(
      Column(
        children: [
          const SizedBox(
            width: 200,
            height: 100,
            child: AndroidView(
              viewType: 'webview',
              layoutDirection: TextDirection.ltr,
            ),
          ),
          Focus(
            focusNode: sibling,
            child: const SizedBox(width: 20, height: 20),
          ),
        ],
      ),
    );
    sibling.requestFocus();
    await tester.pump();
    final embedded = tester
        .widget<Focus>(
          find.descendant(
            of: find.byType(AndroidView),
            matching: find.byType(Focus),
          ),
        )
        .focusNode!;
    expect(sibling.hasFocus, isTrue);

    Future<void> notifyFocus() async {
      await messenger.handlePlatformMessage(
        SystemChannels.platform_views.name,
        SystemChannels.platform_views.codec.encodeMethodCall(
          MethodCall('viewFocused', id),
        ),
        (_) {},
      );
      await tester.pump();
    }

    await notifyFocus();
    expect(embedded.hasFocus, isTrue);
    expect(inputClients, isEmpty);
    expect(cleared, isEmpty);
    creation.complete(7);
    await tester.pumpAndSettle();
    expect(
      inputClients,
      isEmpty,
    ); // No synthetic focus transition on acknowledgement.

    sibling.requestFocus();
    await tester.pump();
    expect(sibling.hasFocus, isTrue);
    expect(cleared, [id]);
    await notifyFocus();
    expect(embedded.hasFocus, isTrue);
    expect(inputClients, [id]);
  });
}
