// Authored probe: Flutter's onstage lookup follows the sliver geometry,
// not whether its box is still mounted for the viewport cache.
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final scrollBody in [true, false]) {
    testWidgets('finder and geometry agree after jump (hasScrollBody: $scrollBody)', (tester) async {
      const leadKey = ValueKey<String>('leading box');
      const fillKey = ValueKey<String>('fill box');
      final controller = ScrollController();
      addTearDown(controller.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            controller: controller,
            cacheExtent: 250,
            slivers: [
              const SliverToBoxAdapter(
                child: SizedBox(key: leadKey, height: 150, width: 150),
              ),
              SliverFillRemaining(
                hasScrollBody: scrollBody,
                child: const SizedBox(key: fillKey),
              ),
            ],
          ),
        ),
      );
      RenderSliver leading() => tester.renderObject<RenderSliver>(
        find.byType(SliverToBoxAdapter, skipOffstage: false),
      );
      RenderSliver fill() => tester.renderObject<RenderSliver>(
        find.byType(SliverFillRemaining, skipOffstage: false),
      );

      expect(controller.offset, 0.0);
      expect(find.byKey(leadKey), findsOneWidget);
      expect(find.byKey(fillKey), findsOneWidget);
      expect(leading().geometry!.visible, isTrue);
      expect(fill().geometry!.visible, isTrue);

      controller.jumpTo(150.0);
      await tester.pumpAndSettle();
      expect(controller.offset, scrollBody ? 150.0 : 0.0);
      expect(find.byKey(leadKey), scrollBody ? findsNothing : findsOneWidget);
      expect(find.byKey(leadKey, skipOffstage: false), findsOneWidget);
      expect(find.byKey(fillKey), findsOneWidget);
      expect(leading().geometry!.visible, !scrollBody);
      expect(leading().geometry!.paintExtent, scrollBody ? 0.0 : 150.0);
      if (scrollBody) {
        expect(leading().geometry!.cacheExtent, greaterThan(0.0));
      }
      expect(fill().geometry!.visible, isTrue);
    });
  }
}
