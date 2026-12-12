import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Inspector capture rebases a follower but omits its external leader', (
    WidgetTester tester,
  ) async {
    final link = LayerLink();
    final followerBranch = GlobalKey();
    final leaderBranch = GlobalKey();
    final follower = GlobalKey();
    final whole = GlobalKey();
    const red = ui.Color(0xffff0000);
    const green = ui.Color(0xff00ff00);
    const blue = ui.Color(0xff0000ff);
    Widget ink(double side, ui.Color color, {Key? key}) =>
        SizedBox(key: key, width: side, height: side, child: ColoredBox(color: color));

    await tester.pumpWidget(
      Directionality(
        textDirection: ui.TextDirection.ltr,
        child: RepaintBoundary(
          child: Stack(
            key: whole,
            fit: StackFit.expand,
            clipBehavior: ui.Clip.none,
            children: <Widget>[
              Positioned(
                left: 30,
                top: 50,
                child: CompositedTransformTarget(
                  key: leaderBranch,
                  link: link,
                  child: ink(16, red),
                ),
              ),
              Positioned(
                left: 90,
                top: 20,
                child: Stack(
                  clipBehavior: ui.Clip.none,
                  key: followerBranch,
                  children: <Widget>[
                    ink(12, blue),
                    CompositedTransformFollower(
                      link: link,
                      showWhenUnlinked: false,
                      child: ink(8, green, key: follower),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
    final box = follower.currentContext!.findRenderObject()! as RenderBox;
    final position = box.localToGlobal(ui.Offset.zero);
    expect(position, const ui.Offset(30, 50));

    await tester.runAsync(() async {
      Future<void> inspect(
        GlobalKey key,
        double margin,
        int width,
        int height,
        List<(int, int, int)> samples,
      ) async {
        final image = (await WidgetInspectorService.instance.screenshot(
          key.currentContext,
          width: 5000,
          height: 5000,
          margin: margin,
        ))!;
        try {
          expect((image.width, image.height), (width, height));
          final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
          for (final (x, y, rgba) in samples) {
            expect(bytes.getUint32((y * width + x) * 4), rgba, reason: 'pixel ($x, $y)');
          }
        } finally {
          image.dispose();
        }
      }

      await inspect(followerBranch, 2, 76, 42, <(int, int, int)>[
        (2, 32, 0x00ff00ff),
        (9, 39, 0x00ff00ff),
        (10, 32, 0),
        (62, 2, 0x0000ffff),
        (74, 2, 0),
      ]);
      await inspect(leaderBranch, 0, 16, 16, <(int, int, int)>[(0, 0, 0xff0000ff)]);
      await inspect(whole, 0, 800, 600, <(int, int, int)>[
        (30, 50, 0x00ff00ff),
        (38, 58, 0xff0000ff),
        (29, 50, 0),
      ]);
    });

    expect(follower.currentContext!.findRenderObject(), same(box));
    expect(box.localToGlobal(ui.Offset.zero), position);
  });
}
