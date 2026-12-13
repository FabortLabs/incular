import 'package:flutter/rendering.dart' show RenderBox, StackParentData;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final direction in TextDirection.values) {
    testWidgets(
      'stack parent data is local under ancestor padding (${direction.name})',
      (WidgetTester tester) async {
        final key = GlobalKey();
        await tester.pumpWidget(
          Directionality(
            textDirection: direction,
            child: Padding(
              padding: const EdgeInsets.all(11),
              child: Stack(
                children: <Widget>[
                  AnimatedPositionedDirectional(
                    start: 5,
                    top: 7,
                    width: 12,
                    height: 16,
                    duration: const Duration(seconds: 2),
                    child: Container(key: key),
                  ),
                ],
              ),
            ),
          ),
        );
        final box = tester.renderObject<RenderBox>(find.byKey(key));
        final parent = box.parentData! as StackParentData;
        final rtl = direction == TextDirection.rtl;
        final local = Offset(rtl ? 761 : 5, 7);
        expect(box.size, const Size(12, 16));
        expect(parent.offset, local);
        expect(box.localToGlobal(Offset.zero), local + const Offset(11, 11));
        expect(parent.top, 7);
        expect(parent.left, rtl ? null : 5);
        expect(parent.right, rtl ? 5 : null);
        expect(parent.width, 12);
        expect(parent.height, 16);
      },
    );
  }
}
