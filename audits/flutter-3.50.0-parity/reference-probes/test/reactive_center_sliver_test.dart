import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a centered nested sliver can change without replacing its viewport',
    (WidgetTester tester) async {
      const center = ValueKey<String>('outer');
      const before = ValueKey<String>('before');
      const after = ValueKey<String>('after');
      const leading = ValueKey<String>('leading');
      late StateSetter change;
      var replacement = false;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            center: center,
            slivers: [
              const SliverToBoxAdapter(
                child: SizedBox(key: leading, height: 100),
              ),
              StatefulBuilder(
                key: center,
                builder: (context, setState) {
                  change = setState;
                  return SliverToBoxAdapter(
                    key: ValueKey<bool>(replacement),
                    child: SizedBox(
                      key: replacement ? after : before,
                      height: 100,
                    ),
                  );
                },
              ),
            ],
          ),
        ),
      );
      final viewport = tester.renderObject(find.byType(Viewport));
      final previousChild = tester.renderObject(find.byKey(before));
      expect(tester.getTopLeft(find.byKey(before)), Offset.zero);
      expect(
        tester.getTopLeft(find.byKey(leading, skipOffstage: false)),
        const Offset(0, -100),
      );

      change(() => replacement = true);
      await tester.pumpAndSettle();
      expect(tester.renderObject(find.byType(Viewport)), same(viewport));
      expect(find.byKey(before), findsNothing);
      expect(
        tester.renderObject(find.byKey(after)),
        isNot(same(previousChild)),
      );
      expect(tester.getTopLeft(find.byKey(after)), Offset.zero);
      expect(tester.getSize(find.byKey(after)), const Size(800, 100));
      expect(
        tester.getTopLeft(find.byKey(leading, skipOffstage: false)),
        const Offset(0, -100),
      );
      expect(tester.takeException(), isNull);
    },
  );
}
