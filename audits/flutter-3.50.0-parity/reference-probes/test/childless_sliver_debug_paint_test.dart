import 'dart:ui';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Recorder extends Fake implements Canvas {
  final List<(String, int, bool)> calls = <(String, int, bool)>[];
  final List<Rect> rects = <Rect>[];

  @override
  void drawCircle(Offset c, double radius, Paint paint) {
    calls.add(('circle', paint.color.toARGB32(), paint.maskFilter != null));
  }

  @override
  void drawLine(Offset p1, Offset p2, Paint paint) {
    calls.add(('line', paint.color.toARGB32(), paint.maskFilter != null));
  }

  @override
  void drawPath(Path path, Paint paint) {
    calls.add(('path', paint.color.toARGB32(), paint.maskFilter != null));
  }

  @override
  void drawRect(Rect rect, Paint paint) {
    calls.add(('rect', paint.color.toARGB32(), paint.maskFilter != null));
    rects.add(rect);
  }
}

class _Context extends PaintingContext {
  _Context(this.canvas) : super(ContainerLayer(), Rect.largest);

  @override
  final Canvas canvas;
}

void main() {
  testWidgets('childless debug sliver omits the padding ring but still paints guides', (
    WidgetTester tester,
  ) async {
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Padding(
          padding: const EdgeInsets.all(10),
          child: Viewport(
            offset: ViewportOffset.zero(),
            slivers: const <Widget>[SliverPadding(padding: EdgeInsets.all(10))],
          ),
        ),
      ),
    );
    final RenderSliverPadding sliver = tester.renderObject<RenderSliverPadding>(
      find.byType(SliverPadding),
    );
    expect(sliver.child, isNull);
    expect(sliver.geometry!.paintExtent, 20);
    final _Recorder canvas = _Recorder();
    debugPaintSizeEnabled = true;
    try {
      sliver.debugPaint(_Context(canvas), const Offset(10, 10));
    } finally {
      debugPaintSizeEnabled = false;
    }
    const int green = 0xff33cc33;
    expect(canvas.calls, <(String, int, bool)>[
      ('circle', green, true),
      ('line', green, true),
      ('path', green, true),
      ('path', green, true),
      ('rect', 0x90909090, false),
    ]);
    expect(canvas.rects, <Rect>[const Rect.fromLTWH(10, 10, 780, 20)]);
  });
}
