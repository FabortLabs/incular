import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('stateful builder propagates a changing flex to its row', (
    tester,
  ) async {
    var flex = 1;
    late StateSetter update;
    const fixed = ValueKey<String>('fixed');
    const built = ValueKey<String>('built');
    const peer = ValueKey<String>('peer');
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            width: 100,
            height: 20,
            child: Row(
              children: [
                const SizedBox(key: fixed, width: 20, height: 10),
                Builder(
                  builder: (_) => StatefulBuilder(
                    builder: (_, setState) {
                      update = setState;
                      return Expanded(
                        flex: flex,
                        child: const SizedBox(key: built, width: 5, height: 10),
                      );
                    },
                  ),
                ),
                const Expanded(
                  child: SizedBox(key: peer, width: 15, height: 10),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    final child = tester.element(find.byKey(built));
    final render = tester.renderObject(find.byKey(built));
    final row = tester.renderObject<RenderFlex>(find.byType(Row));
    for (final (weight, width, peerWidth, intrinsic) in [
      (1, 40.0, 40.0, 50.0),
      (3, 60.0, 20.0, 80.0),
      (1, 40.0, 40.0, 50.0),
    ]) {
      if (weight != flex) {
        update(() => flex = weight);
        await tester.pump();
      }
      expect(tester.element(find.byKey(built)), same(child));
      expect(tester.renderObject(find.byKey(built)), same(render));
      final a = tester.getRect(find.byKey(fixed));
      final b = tester.getRect(find.byKey(built));
      final c = tester.getRect(find.byKey(peer));
      expect(a.size, const Size(20, 10));
      expect(b.size, Size(width, 10));
      expect(c.size, Size(peerWidth, 10));
      expect(b.topLeft, a.topRight);
      expect(c.topLeft, b.topRight);
      expect(row.getMaxIntrinsicWidth(20), intrinsic);
    }
  });
}
