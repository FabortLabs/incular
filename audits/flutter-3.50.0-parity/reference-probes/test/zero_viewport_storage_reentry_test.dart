import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a zero-height list does not donate its saved pixels to another key',
    (tester) async {
      final controller = ScrollController(initialScrollOffset: 91);
      final storage = PageStorageBucket();
      addTearDown(controller.dispose);
      Widget scene(String? address, double height) => Directionality(
        textDirection: TextDirection.ltr,
        child: PageStorage(
          bucket: storage,
          child: Align(
            alignment: Alignment.topLeft,
            child: address == null
                ? const SizedBox.shrink()
                : SizedBox(
                    key: PageStorageKey<String>(address),
                    width: 200,
                    height: height,
                    child: ListView(
                      controller: controller,
                      children: const [SizedBox(height: 2000)],
                    ),
                  ),
          ),
        ),
      );
      await tester.pumpWidget(scene('saved', 200));
      expect(controller.offset, 91);
      controller.jumpTo(420);
      await tester.pump();
      await tester.pumpWidget(scene(null, 0));
      expect(controller.hasClients, isFalse);

      await tester.pumpWidget(scene('saved', 0));
      expect(controller.hasClients, isTrue);
      expect(controller.position.viewportDimension, 0);

      await tester.pumpWidget(scene('fresh', 200));
      expect(controller.offset, 91);
      await tester.pumpWidget(scene('saved', 0));
      final retained = controller.position;
      await tester.pumpWidget(scene('saved', 200));
      expect(controller.position, same(retained));
      expect(controller.offset, 420);
    },
  );
}
