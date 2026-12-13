import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'dimension changes never replace the SizedBox render or its child',
    (tester) async {
      final wrapper = GlobalKey();
      final child = GlobalKey();
      Widget make(Size? size, bool hasChild) => Center(
        child: SizedBox.fromSize(
          key: wrapper,
          size: size,
          child: hasChild ? SizedBox(key: child, width: 13, height: 17) : null,
        ),
      );
      await tester.pumpWidget(make(null, true));
      final slot = tester.renderObject(find.byKey(wrapper));
      final paint = tester.renderObject(find.byKey(child));
      expect(paint.parent, same(slot));
      for (final (size, hasChild, expected) in <(Size?, bool, Size)>[
        (null, true, const Size(13, 17)),
        (const Size(30, 40), true, const Size(30, 40)),
        (null, true, const Size(13, 17)),
        (null, false, Size.zero),
        (const Size(30, 40), false, const Size(30, 40)),
      ]) {
        await tester.pumpWidget(make(size, hasChild));
        expect(tester.renderObject(find.byKey(wrapper)), same(slot));
        expect(tester.getSize(find.byKey(wrapper)), expected);
        if (hasChild) {
          expect(tester.renderObject(find.byKey(child)), same(paint));
          expect(tester.getSize(find.byKey(child)), expected);
        } else {
          expect(find.byKey(child), findsNothing);
        }
      }
    },
  );
}
