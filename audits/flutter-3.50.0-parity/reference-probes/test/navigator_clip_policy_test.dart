import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('navigator clip policy controls overflow in a live overlay', (tester) async {
    final navigator = GlobalKey<NavigatorState>();
    final surface = GlobalKey();
    Widget scene(Clip clip) {
      return Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: RepaintBoundary(
            key: surface,
            child: SizedBox.square(
              dimension: 100,
              child: ColoredBox(
                color: const Color(0xffffffff),
                child: Stack(
                  children: [
                    Positioned(
                      left: 30,
                      top: 30,
                      width: 40,
                      height: 40,
                      child: Navigator(
                        key: navigator,
                        clipBehavior: clip,
                        onGenerateRoute: (settings) => PageRouteBuilder<void>(
                          settings: settings,
                          transitionDuration: Duration.zero,
                          pageBuilder: (_, _, _) => const SizedBox.expand(),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
    }

    await tester.pumpWidget(scene(Clip.hardEdge));
    final entry = OverlayEntry(
      builder: (_) => const Positioned(
        left: -8,
        top: 12,
        width: 20,
        height: 10,
        child: ColoredBox(color: Color(0xffff0000)),
      ),
    );
    navigator.currentState!.overlay!.insert(entry);
    await tester.pump();

    Future<List<List<int>>?> pixels() {
      return tester.runAsync(() async {
        final boundary = surface.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final image = await boundary.toImage();
        final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!.buffer
            .asUint8List();
        final result = [
          for (final x in [24, 33])
            bytes.sublist((45 * image.width + x) * 4, (45 * image.width + x) * 4 + 4),
        ];
        image.dispose();
        return result;
      });
    }

    expect(await pixels(), [
      [255, 255, 255, 255],
      [255, 0, 0, 255],
    ]);
    await tester.pumpWidget(scene(Clip.none));
    expect(await pixels(), [
      [255, 0, 0, 255],
      [255, 0, 0, 255],
    ]);
    entry.remove();
    entry.dispose();
  });
}
