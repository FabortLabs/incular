import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a flex ignores the original roundoff but clips a representable overflow',
    (WidgetTester tester) async {
      const child = ValueKey<String>('flex sized child');
      const row = ValueKey<String>('flex row');
      Widget scene(double width, double cap) => Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 500,
            height: 400,
            child: OverflowBox(
              alignment: Alignment.topLeft,
              minWidth: 0,
              maxWidth: cap,
              minHeight: 0,
              maxHeight: 400,
              child: Flex(
                key: row,
                direction: Axis.horizontal,
                mainAxisSize: MainAxisSize.min,
                clipBehavior: Clip.hardEdge,
                children: [SizedBox(key: child, width: width, height: 100)],
              ),
            ),
          ),
        ),
      );

      const preciseChild = 438.8571428571429;
      const preciseCap = 438.85714285714283;
      await tester.pumpWidget(scene(preciseChild, preciseCap));
      expect(tester.getSize(find.byKey(row)), const Size(preciseCap, 100));
      expect(tester.getSize(find.byKey(child)), const Size(preciseChild, 100));
      expect(tester.takeException(), isNull);
      expect(find.byKey(row), isNot(paints..clipRect()));

      const nativeChild = 438.857147216796875;
      const nativeCap = 438.85711669921875;
      await tester.pumpWidget(scene(nativeChild, nativeCap));
      expect(tester.getSize(find.byKey(row)), const Size(nativeCap, 100));
      expect(tester.getSize(find.byKey(child)), const Size(nativeChild, 100));
      expect(tester.takeException(), isA<FlutterError>());
      expect(
        find.byKey(row),
        paints..clipRect(rect: const Rect.fromLTWH(0, 0, nativeCap, 100)),
      );
    },
  );
}
