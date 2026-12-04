import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'The pinned test engine composes overlapping clips and keeps disjoint clips separate',
    (tester) async {
      final shared = ValueNotifier((true, true));
      addTearDown(shared.dispose);
      final key = GlobalKey();
      final group = BackdropKey();
      final separate = BackdropKey();
      const filter = ui.ColorFilter.matrix(<double>[
        0.5,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
      ]);
      Widget stage(double x, bool grouped) => Positioned(
        left: x,
        top: 3,
        width: 20,
        height: 14,
        child: ClipRect(
          child: grouped
              ? BackdropFilter.grouped(
                  filter: filter,
                  child: const SizedBox.expand(),
                )
              : BackdropFilter(
                  filter: filter,
                  backdropGroupKey: separate,
                  child: const SizedBox.expand(),
                ),
        ),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox(
              width: 45,
              height: 20,
              child: RepaintBoundary(
                key: key,
                child: BackdropGroup(
                  backdropKey: group,
                  child: ValueListenableBuilder<(bool, bool)>(
                    valueListenable: shared,
                    builder: (_, common, _) => Stack(
                      children: [
                        const Positioned.fill(
                          child: ColoredBox(color: Color(0xfff02010)),
                        ),
                        stage(5, true),
                        stage(common.$2 ? 15 : 25, common.$1),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final render = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      for (final (common, overlap) in [
        (true, true),
        (false, true),
        (true, true),
        (true, false),
        (false, false),
        (true, false),
      ]) {
        shared.value = (common, overlap);
        await tester.pump();
        final rgba = (await tester.runAsync(() async {
          final image = await render.toImage();
          final rgba = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          image.dispose();
          return rgba.buffer.asUint8List();
        }))!;
        for (var y = 0; y < 20; y++) {
          for (var x = 0; x < 45; x++) {
            final at = (y * 45 + x) * 4;
            final covered =
                x >= 5 && x < (overlap ? 35 : 45) && y >= 3 && y < 17;
            final twice = covered && overlap && x >= 15 && x < 25;
            expect(rgba.sublist(at, at + 4), [
              !covered
                  ? 240
                  : twice
                  ? 60
                  : 120,
              32,
              16,
              255,
            ], reason: 'shared=$common, overlap=$overlap: ($x, $y)');
          }
        }
      }
    },
  );
}
