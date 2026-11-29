import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a paint-only scale does not rescale a scrollable touch', (tester) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Transform.scale(
          scale: 2,
          transformHitTests: false,
          child: Center(
            child: SizedBox(
              width: 200,
              child: ListView.builder(
                controller: controller,
                cacheExtent: 0,
                itemCount: 50,
                itemBuilder: (_, int index) => SizedBox(height: 100, child: Text('Tile $index')),
              ),
            ),
          ),
        ),
      ),
    );

    await tester.dragFrom(const Offset(400, 300), const Offset(0, -100));
    await tester.pump();
    expect(controller.offset, 100);
  });
}
