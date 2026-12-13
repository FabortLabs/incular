// Authored: use Flutter's real AndroidView and observe the host channel.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'AndroidView creates once when its layout first becomes nonempty',
    (tester) async {
      final creates = <Map<Object?, Object?>>[];
      final resizes = <Map<Object?, Object?>>[];
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
        call,
      ) async {
        if (call.method == 'create') {
          creates.add((call.arguments as Map).cast<Object?, Object?>());
          return 7;
        }
        if (call.method == 'resize') {
          final args = (call.arguments as Map).cast<Object?, Object?>();
          resizes.add(args);
          return <String, Object?>{
            'width': args['width'],
            'height': args['height'],
          };
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(
          SystemChannels.platform_views,
          null,
        ),
      );

      Future<void> layout(double width, double height) async {
        await tester.pumpWidget(
          Center(
            child: SizedBox(
              width: width,
              height: height,
              child: const AndroidView(
                viewType: 'webview',
                layoutDirection: TextDirection.ltr,
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      for (final (width, height) in [(0.0, 0.0), (200.0, 0.0), (0.0, 100.0)]) {
        await layout(width, height);
        expect(creates, isEmpty);
        expect(resizes, isEmpty);
      }

      await layout(200, 100);
      expect(creates, hasLength(1));
      expect(
        (creates.single['width'], creates.single['height']),
        (200.0, 100.0),
      );

      await layout(0, 100);
      expect(creates, hasLength(1));
      expect(resizes, isEmpty);
      await layout(200, 100);
      expect(creates, hasLength(1));
      expect(
        resizes.every((call) => call['id'] == creates.single['id']),
        isTrue,
      );
    },
  );
}
