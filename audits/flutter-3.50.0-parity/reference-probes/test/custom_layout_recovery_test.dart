import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _RecoveringDelegate extends MultiChildLayoutDelegate {
  _RecoveringDelegate(this.stage) : super(relayout: stage);

  final ValueNotifier<int> stage;

  @override
  Size getSize(BoxConstraints constraints) => const Size(200, 300);

  @override
  void performLayout(Size size) {
    switch (stage.value) {
      case 0:
        layoutChild(0, BoxConstraints.tight(const Size(100, 40)));
        positionChild(0, const Offset(5, 7));
      case 1:
        layoutChild(0, BoxConstraints.tight(const Size(135, 55)));
        positionChild(1, const Offset(77, 93));
      case 2:
        layoutChild(0, BoxConstraints.tight(const Size(73, 42)));
        positionChild(0, const Offset(13, 19));
    }
  }

  @override
  bool shouldRelayout(_RecoveringDelegate oldDelegate) => false;
}

void main() {
  testWidgets(
    'a valid relayout recovers the same mounted child after a failed position',
    (tester) async {
      final stage = ValueNotifier<int>(0);
      addTearDown(stage.dispose);
      const key = ValueKey('recovering child');
      await tester.pumpWidget(
        Center(
          child: CustomMultiChildLayout(
            delegate: _RecoveringDelegate(stage),
            children: [
              LayoutId(
                id: 0,
                child: const ColoredBox(key: key, color: Color(0xffffffff)),
              ),
            ],
          ),
        ),
      );
      final child = find.byKey(key);
      final render = tester.renderObject(child);
      expect(tester.getRect(child), const Rect.fromLTWH(305, 157, 100, 40));

      stage.value = 1;
      await tester.pump();
      final failure = tester.takeException();
      expect(failure, isA<FlutterError>());
      expect(failure.toString(), contains('There is no child with the id "1"'));

      stage.value = 2;
      await tester.pump();
      expect(tester.takeException(), isNull);
      expect(tester.renderObject(child), same(render));
      expect(tester.getRect(child), const Rect.fromLTWH(313, 169, 73, 42));
    },
  );
}
