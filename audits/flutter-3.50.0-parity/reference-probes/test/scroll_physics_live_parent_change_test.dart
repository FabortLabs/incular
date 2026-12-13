import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _BouncingBehavior extends ScrollBehavior {
  const _BouncingBehavior();

  @override
  ScrollPhysics getScrollPhysics(BuildContext context) =>
      const BouncingScrollPhysics();
}

class _Wrapper extends ScrollPhysics {
  const _Wrapper({super.parent});

  @override
  _Wrapper applyTo(ScrollPhysics? ancestor) =>
      _Wrapper(parent: buildParent(ancestor));
}

class _CovariantParent extends ScrollPhysics {
  const _CovariantParent({super.parent});

  @override
  _CovariantParent applyTo(ScrollPhysics? ancestor) =>
      _CovariantParent(parent: buildParent(ancestor));

  @override
  bool shouldUpdate(covariant _CovariantParent old) => super.shouldUpdate(old);
}

void main() {
  testWidgets(
    'replacing a live parent changes real drag boundaries without resetting pixels',
    (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      Widget scene(ScrollPhysics parent) => Directionality(
        textDirection: TextDirection.ltr,
        child: ScrollConfiguration(
          behavior: const _BouncingBehavior(),
          child: ListView.builder(
            physics: _Wrapper(parent: parent),
            controller: controller,
            itemCount: 10,
            itemExtent: 140,
            itemBuilder: (_, _) => const ColoredBox(color: Color(0xffffffff)),
          ),
        ),
      );

      await tester.pumpWidget(scene(const ClampingScrollPhysics()));
      final first = controller.position;
      final end = first.maxScrollExtent;
      Future<double> drag() async {
        controller.jumpTo(end - 5);
        await tester.pump();
        final gesture = await tester.startGesture(const Offset(400, 340));
        for (var index = 0; index < 3; index++) {
          await gesture.moveBy(const Offset(0, -30));
          await tester.pump(const Duration(milliseconds: 80));
        }
        final held = controller.offset;
        await gesture.up();
        await tester.pumpAndSettle();
        return held;
      }

      expect(await drag(), end);
      expect(controller.offset, end);
      await tester.pumpWidget(scene(const _CovariantParent()));
      expect(controller.position, isNot(same(first)));
      expect(controller.offset, end);
      expect(controller.position.maxScrollExtent, end);
      expect(await drag(), greaterThan(end));
      expect(controller.offset, closeTo(end, 0.01));
    },
  );
}
