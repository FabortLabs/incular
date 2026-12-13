import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('planar hits accept either nonzero homogeneous divisor', (
    tester,
  ) async {
    const childKey = ValueKey('target');
    final hits = <Offset>[];
    RenderBox? retained;

    for (final sign in [1.0, -1.0, 1.0]) {
      final matrix = Matrix4.diagonal3Values(sign, sign, 1)
        ..setEntry(3, 0, sign / 16)
        ..setEntry(3, 3, sign);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Stack(
            children: [
              Positioned(
                left: 10,
                top: 15,
                child: Transform(
                  transform: matrix,
                  child: Listener(
                    key: childKey,
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: (event) => hits.add(event.localPosition),
                    child: const SizedBox(width: 20, height: 30),
                  ),
                ),
              ),
            ],
          ),
        ),
      );
      final child = tester.renderObject<RenderBox>(find.byKey(childKey));
      expect(child, same(retained ?? child));
      retained = child;
      const local = Offset(16, 10);
      const contact = Offset(18, 20);
      expect(child.localToGlobal(local), contact);
      await tester.tapAt(const Offset(26, 20)); // The inverse horizon.
      expect(hits, isEmpty);
      await tester.tapAt(contact);
      expect(hits, [local], reason: 'homogeneous divisor sign $sign');
      hits.clear();
    }
  });
}
