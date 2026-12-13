import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Behavior extends ScrollBehavior {
  const _Behavior(this.stretch);

  final bool stretch;

  @override
  TargetPlatform getPlatform(BuildContext context) => TargetPlatform.android;

  @override
  bool shouldNotify(_Behavior oldDelegate) => stretch != oldDelegate.stretch;

  @override
  Widget buildOverscrollIndicator(
    BuildContext context,
    Widget child,
    ScrollableDetails details,
  ) {
    if (stretch) {
      return StretchingOverscrollIndicator(
        axisDirection: details.direction,
        child: child,
      );
    }
    return GlowingOverscrollIndicator(
      axisDirection: details.direction,
      color: const Color(0xffffffff),
      child: child,
    );
  }
}

void main() {
  testWidgets('Inherited indicator replacement retires a held pull', (
    tester,
  ) async {
    final controller = ScrollController();
    final boundary = GlobalKey();
    final marker = GlobalKey();
    final view = CustomScrollView(
      controller: controller,
      slivers: [
        SliverToBoxAdapter(
          child: ColoredBox(
            key: marker,
            color: const Color(0xffff0000),
            child: const SizedBox(height: 50),
          ),
        ),
        const SliverToBoxAdapter(child: SizedBox(height: 900)),
      ],
    );

    Widget scene(bool stretch) => Directionality(
      textDirection: TextDirection.ltr,
      child: MediaQuery(
        data: const MediaQueryData(size: Size(800, 600)),
        child: RepaintBoundary(
          key: boundary,
          child: ScrollConfiguration(behavior: _Behavior(stretch), child: view),
        ),
      ),
    );

    Future<Uint8List> capture() async {
      final render = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundary),
      );
      return (await tester.runAsync(() async {
        final image = await render.toImage();
        try {
          expect((image.width, image.height), (800, 600));
          final pixels = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          return Uint8List.fromList(pixels.buffer.asUint8List());
        } finally {
          image.dispose();
        }
      }))!;
    }

    List<int> pixel(Uint8List bytes, int y) {
      final offset = (y * 800 + 400) * 4;
      return bytes.sublist(offset, offset + 4);
    }

    await tester.pumpWidget(scene(true));
    final initialElement = tester.element(find.byKey(marker));
    final rest = await capture();
    expect(pixel(rest, 49), [255, 0, 0, 255]);
    expect(pixel(rest, 55), [0, 0, 0, 0]);

    final gesture = await tester.startGesture(const Offset(400, 75));
    await gesture.moveBy(const Offset(0, 200));
    await tester.pumpAndSettle();
    final held = tester.widget<StretchEffect>(find.byType(StretchEffect));
    expect(held.stretchStrength, greaterThan(0.0));
    final pulled = await capture();
    final red = <int>[255, 0, 0, 255];
    int redRows(Uint8List frame) =>
        Iterable<int>.generate(600)
            .where((y) => listEquals(pixel(frame, y), red))
            .length;
    expect(redRows(pulled), greaterThan(redRows(rest)));

    await tester.pumpWidget(scene(false));
    expect(find.byType(StretchEffect), findsNothing);
    final glow = await capture();
    expect(listEquals(glow, rest), isTrue);
    await gesture.up();
    await tester.pumpAndSettle();

    await tester.pumpWidget(scene(true));
    expect(
      tester.widget<StretchEffect>(find.byType(StretchEffect)).stretchStrength,
      0.0,
    );
    final restored = await capture();
    expect(listEquals(restored, rest), isTrue);

    await tester.pumpWidget(scene(false));
    final glowGesture = await tester.startGesture(const Offset(400, 75));
    await glowGesture.moveBy(const Offset(0, 200));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 32));
    final glowing = await capture();
    expect(listEquals(glowing, rest), isFalse);

    await tester.pumpWidget(scene(true));
    final newStretch = await capture();
    expect(listEquals(newStretch, rest), isTrue);
    await glowGesture.up();
    await tester.pumpAndSettle();
    await tester.pumpWidget(scene(false));
    final newGlow = await capture();
    expect(listEquals(newGlow, rest), isTrue);

    expect(tester.element(find.byKey(marker)), same(initialElement));
    expect(controller.offset, 0.0);
    await tester.pumpWidget(const SizedBox());
    controller.dispose();
  });
}
