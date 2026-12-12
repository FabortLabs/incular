import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class LinuxScrollBehavior extends ScrollBehavior {
  const LinuxScrollBehavior();

  @override
  TargetPlatform getPlatform(BuildContext context) => TargetPlatform.linux;
}

void main() {
  for (final mode in ['release', 'hold', 'cancel', 'move away']) {
    testWidgets('Automatic scrollbar track: $mode', (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: MediaQuery(
            data: const MediaQueryData(),
            child: ScrollConfiguration(
              behavior: const LinuxScrollBehavior(),
              child: SingleChildScrollView(
                controller: controller,
                child: const SizedBox(width: 4000, height: 4000),
              ),
            ),
          ),
        ),
      );
      expect(find.byType(RawScrollbar), findsOneWidget);
      controller.jumpTo(20);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      final touch = await tester.startGesture(const Offset(797, 240));
      await tester.pump();
      expect(controller.offset, 20);

      switch (mode) {
        case 'release':
          await touch.up();
          await tester.pump();
        case 'hold':
          break;
        case 'cancel':
          await touch.cancel();
        case 'move away':
          await touch.moveTo(const Offset(750, 240));
          await touch.up();
      }

      if (mode == 'release' || mode == 'hold') {
        expect(controller.offset, 20);
        await tester.pump(const Duration(milliseconds: 50));
        expect(controller.offset, closeTo(260, 0.01));
        await tester.pump(const Duration(milliseconds: 50));
        expect(controller.offset, 500);
        if (mode == 'hold') {
          await touch.up();
        }
      }
      await tester.pump(const Duration(milliseconds: 170));
      // The track won the tap-down before cancel or motion. Those later
      // packets must not undo or repeat its one programmatic page.
      expect(controller.offset, 500);
    });
  }
}
