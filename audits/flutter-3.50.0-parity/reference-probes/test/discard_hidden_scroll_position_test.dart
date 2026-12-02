import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Discarding a never laid out overlay does not affect the next scroll position',
    (WidgetTester tester) async {
      final ScrollController controller = ScrollController();
      addTearDown(controller.dispose);
      final GlobalKey<OverlayState> overlay = GlobalKey<OverlayState>();
      final List<ScrollNotification> events = <ScrollNotification>[];
      OverlayEntry scroller({bool maintainState = false}) => OverlayEntry(
        maintainState: maintainState,
        builder: (_) => SingleChildScrollView(
          controller: controller,
          child: const SizedBox(height: 1200),
        ),
      );
      final OverlayEntry hidden = scroller(maintainState: true);
      final OverlayEntry foreground = OverlayEntry(
        opaque: true,
        builder: (_) => const Text('visible'),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: NotificationListener<ScrollNotification>(
            onNotification: (ScrollNotification event) {
              events.add(event);
              return false;
            },
            child: Overlay(
              key: overlay,
              initialEntries: <OverlayEntry>[hidden, foreground],
            ),
          ),
        ),
      );
      expect(hidden.mounted, isTrue);
      expect(controller.hasClients, isTrue);
      expect(controller.position.hasContentDimensions, isFalse);
      expect(events, isEmpty);

      hidden.remove();
      await tester.pump();
      hidden.dispose();
      expect(hidden.mounted, isFalse);
      expect(foreground.mounted, isTrue);
      expect(controller.hasClients, isFalse);
      expect(events, isEmpty);

      final OverlayEntry replacement = scroller();
      overlay.currentState!.insert(replacement);
      await tester.pump();
      expect(controller.hasClients, isTrue);
      expect(controller.position.hasContentDimensions, isTrue);
      expect(controller.offset, 0.0);
      expect(events, isEmpty);
      controller.jumpTo(60);
      expect(controller.offset, 60.0);
      expect(events, <Matcher>[
        isA<ScrollStartNotification>(),
        isA<ScrollUpdateNotification>(),
        isA<ScrollEndNotification>(),
      ]);

      for (final OverlayEntry entry in <OverlayEntry>[
        replacement,
        foreground,
      ]) {
        entry.remove();
        entry.dispose();
      }
      await tester.pump();
    },
  );
}
