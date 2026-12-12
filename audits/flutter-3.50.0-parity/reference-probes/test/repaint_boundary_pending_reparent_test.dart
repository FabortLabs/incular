import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a dirty boundary can move into and out of an opacity scope', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
    Widget scene({required bool moved, required Color color}) {
      final boundary = RepaintBoundary(
        key: key,
        child: ColoredBox(
          color: color,
          child: const SizedBox(width: 12, height: 13),
        ),
      );
      return Directionality(
        textDirection: TextDirection.ltr,
        child: Stack(
          children: <Widget>[
            if (!moved) boundary,
            if (moved)
              Padding(
                padding: const EdgeInsets.all(50),
                child: Opacity(opacity: 0.5, child: boundary),
              ),
          ],
        ),
      );
    }

    await tester.pumpWidget(
      scene(moved: false, color: const Color(0xFFFFFFFF)),
    );
    final finder = find.byKey(key);
    final render = tester.renderObject<RenderRepaintBoundary>(finder);
    final layer = render.debugLayer;
    expect(layer, isA<OffsetLayer>());
    expect(tester.getTopLeft(finder), Offset.zero);
    render.markNeedsCompositingBitsUpdate();
    render.markNeedsPaint();

    await tester.pumpWidget(scene(moved: true, color: const Color(0xFF000000)));
    expect(tester.takeException(), isNull);
    expect(tester.renderObject(finder), same(render));
    expect(render.debugLayer, same(layer));
    expect(tester.getTopLeft(finder), const Offset(50, 50));
    final opacity = tester.renderObject<RenderOpacity>(find.byType(Opacity));
    expect(opacity.needsCompositing, isTrue);
    expect(opacity.debugLayer, isA<OpacityLayer>());
    expect((opacity.debugLayer! as OpacityLayer).alpha, 128);

    render.markNeedsCompositingBitsUpdate();
    await tester.pumpWidget(
      scene(moved: false, color: const Color(0xFFFFFFFF)),
    );
    expect(tester.takeException(), isNull);
    expect(tester.renderObject(finder), same(render));
    expect(render.debugLayer, same(layer));
    expect(tester.getTopLeft(finder), Offset.zero);
    expect(opacity.attached, isFalse);
  });
}
